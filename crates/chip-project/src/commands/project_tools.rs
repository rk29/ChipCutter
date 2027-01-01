//! D7 Project Properties, Tool Library, Material Presets, & Machine Swap command handlers
//! (`UpdateProjectProperties`, `ApplyMatchingMaterialPresets`, `SwapProjectMachine`,
//! `AddProjectTool`, `UpdateProjectTool`, `DuplicateProjectTool`, `RemoveProjectTool`,
//! `PruneUnusedProjectTools`, `SyncProjectTools`, `UpsertProjectToolPreset`,
//! `RemoveProjectToolPreset`).

use std::collections::{BTreeMap, BTreeSet};

use chip_cam::StrategyParams;
use chip_machines::{MachineDefinition, builtin_generic_machine, resolve_machine_definition_in};
use chip_math::DisplayUnit;
use chip_tools::{CuttingPreset, ProjectMaterialSelection, Tool, ToolId};
use serde::{Deserialize, Serialize};

use crate::{
    commands::{
        CommandError, CommandOutcome, sketches::reevaluate_all_sketches_and_dirty,
        validate_trimmed_id, validate_trimmed_name,
    },
    document::{
        MachineToolSwapSummary, ProjectDocument, ToolSwapChoice, initial_preset_id_for_material,
        recommend_preset_for_material,
    },
    history::UndoHistory,
    mutations::mark_ops_dirty_with_rest_and_carryover,
    query::QueryContext,
};

/// Serializable tool replacement choice accepted by [`crate::ProjectCommand::SwapProjectMachine`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SwapToolChoice {
    /// Replace the referenced project tool with an explicit [`Tool`] definition.
    ReplaceWith { tool: Box<Tool> },
    /// Replace the referenced project tool by looking up `replacement_tool_id` in the target
    /// machine's starter tools or [`QueryContext::tool_library`].
    ReplaceWithId { replacement_tool_id: ToolId },
    /// Keep the existing embedded project tool unchanged.
    KeepExisting,
}

impl From<ToolSwapChoice> for SwapToolChoice {
    fn from(choice: ToolSwapChoice) -> Self {
        match choice {
            ToolSwapChoice::ReplaceWith(tool) => Self::ReplaceWith { tool },
            ToolSwapChoice::KeepExisting => Self::KeepExisting,
        }
    }
}

pub(crate) struct UpdateProjectPropertiesArgs {
    pub name: Option<String>,
    pub display_units: Option<DisplayUnit>,
    pub workpiece_material: Option<ProjectMaterialSelection>,
    pub machine_id: Option<String>,
    pub machine_file: Option<String>,
    pub machine_definition: Option<Box<MachineDefinition>>,
    pub sync_setups: bool,
    pub apply_matching_presets: bool,
    pub undo_label: Option<String>,
    pub undo_coalesce_key: Option<String>,
}

pub(crate) struct SwapProjectMachineArgs {
    pub target_machine_id: String,
    pub target_machine_file: Option<String>,
    pub target_machine_definition: Option<Box<MachineDefinition>>,
    pub sync_setups: bool,
    pub choices: BTreeMap<ToolId, SwapToolChoice>,
    pub prune_unused: bool,
    pub undo_label: Option<String>,
}

fn merge_unique_ids(dst: &mut Vec<String>, src: Vec<String>) {
    for id in src {
        if !dst.iter().any(|existing| existing == &id) {
            dst.push(id);
        }
    }
}

fn validate_positive_param(val: f64, field: &'static str) -> Result<(), CommandError> {
    if !val.is_finite() {
        return Err(CommandError::InvalidCuttingParams {
            field,
            reason: "must be finite",
        });
    }
    if val <= 0.0 {
        return Err(CommandError::InvalidCuttingParams {
            field,
            reason: "must be positive (> 0)",
        });
    }
    Ok(())
}

fn validate_cutting_preset(preset: &CuttingPreset) -> Result<CuttingPreset, CommandError> {
    let id = validate_trimmed_id(&preset.id, "cutting preset")?;
    let name = validate_trimmed_name(&preset.name, "cutting preset")?;
    let material = validate_trimmed_name(&preset.material, "preset material")?;

    validate_positive_param(preset.spindle_rpm, "spindle_rpm")?;
    validate_positive_param(preset.surface_speed_m_min, "surface_speed_m_min")?;
    validate_positive_param(preset.cutting_feed_mm_min, "cutting_feed_mm_min")?;
    validate_positive_param(preset.chipload_mm_tooth, "chipload_mm_tooth")?;
    validate_positive_param(preset.lead_feed_mm_min, "lead_feed_mm_min")?;
    validate_positive_param(preset.ramp_feed_mm_min, "ramp_feed_mm_min")?;
    validate_positive_param(preset.plunge_feed_mm_min, "plunge_feed_mm_min")?;
    validate_positive_param(preset.default_stepdown_mm, "default_stepdown_mm")?;
    validate_positive_param(preset.default_stepover_mm, "default_stepover_mm")?;
    if let Some(opt) = preset.optimal_load_mm {
        validate_positive_param(opt, "optimal_load_mm")?;
    }

    let mut normalized = preset.clone();
    normalized.id = id;
    normalized.name = name;
    normalized.material = material;
    if let Some(ref mid) = normalized.material_id {
        let trimmed_mid = mid.trim();
        normalized.material_id = (!trimmed_mid.is_empty()).then(|| trimmed_mid.to_string());
    }
    Ok(normalized)
}

fn validate_and_normalize_tool(tool: &Tool) -> Result<Tool, CommandError> {
    let trimmed_id = validate_trimmed_id(&tool.id.0, "tool")?;
    let trimmed_name = validate_trimmed_name(&tool.name, "tool")?;

    let mut normalized = tool.clone();
    normalized.id = ToolId(trimmed_id.clone());
    normalized.name = trimmed_name;

    normalized
        .validate()
        .map_err(|e| CommandError::InvalidToolGeometry {
            tool_id: trimmed_id.clone(),
            reason: e.to_string(),
        })?;

    let mut seen_presets = BTreeSet::new();
    let mut normalized_presets = Vec::with_capacity(normalized.presets.len());
    for preset in &normalized.presets {
        let p = validate_cutting_preset(preset)?;
        if !seen_presets.insert(p.id.clone()) {
            return Err(CommandError::DuplicateId {
                entity: "cutting preset",
                id: p.id,
            });
        }
        normalized_presets.push(p);
    }
    normalized.presets = normalized_presets;
    Ok(normalized)
}

fn validate_material_selection(
    sel: &ProjectMaterialSelection,
) -> Result<ProjectMaterialSelection, CommandError> {
    let trimmed_id = sel.material_id.trim();
    if trimmed_id.is_empty() {
        return Err(CommandError::EmptyName {
            entity: "workpiece material",
        });
    }
    let mut normalized = sel.clone();
    normalized.material_id = trimmed_id.to_string();

    if let Some(ref custom_name) = normalized.custom_name {
        let trimmed_custom = custom_name.trim();
        if trimmed_custom.is_empty() {
            return Err(CommandError::EmptyName {
                entity: "custom workpiece material",
            });
        }
        normalized.custom_name = Some(trimmed_custom.to_string());
    }
    for (field, val_opt) in [
        (
            "custom_specific_cutting_energy",
            normalized.custom_specific_cutting_energy,
        ),
        (
            "custom_specific_cutting_force",
            normalized.custom_specific_cutting_force,
        ),
        (
            "custom_min_chip_thickness_mm",
            normalized.custom_min_chip_thickness_mm,
        ),
    ] {
        if let Some(v) = val_opt
            && (!v.is_finite() || v <= 0.0)
        {
            return Err(CommandError::InvalidProperty {
                field,
                reason: "must be finite and positive (> 0)".to_string(),
            });
        }
    }
    Ok(normalized)
}

fn resolve_target_machine(
    requested_id: Option<&str>,
    explicit_def: Option<&MachineDefinition>,
    fallback_id: &str,
    ctx: &QueryContext<'_>,
) -> Result<MachineDefinition, CommandError> {
    if let Some(def) = explicit_def {
        def.validate().map_err(|e| CommandError::InvalidProperty {
            field: "machine_definition",
            reason: e.to_string(),
        })?;
        if let Some(raw_id) = requested_id {
            let trimmed = validate_trimmed_id(raw_id, "machine")?;
            if !def.id.eq_ignore_ascii_case(&trimmed) {
                return Err(CommandError::InvalidProperty {
                    field: "machine_id",
                    reason: format!(
                        "requested machine_id '{trimmed}' does not match provided machine_definition '{}'",
                        def.id
                    ),
                });
            }
        }
        return Ok(def.clone());
    }

    if let Some(raw_id) = requested_id {
        let trimmed = raw_id.trim();
        if trimmed.is_empty() {
            return Err(CommandError::EmptyId { entity: "machine" });
        }
        return resolve_machine_definition_in(trimmed, None, ctx.project_dir).map_err(|_| {
            CommandError::UnknownMachine {
                machine_id: trimmed.to_string(),
            }
        });
    }

    resolve_machine_definition_in(fallback_id, None, ctx.project_dir).or_else(|_| {
        if fallback_id.eq_ignore_ascii_case(chip_machines::DEFAULT_MACHINE_ID) {
            Ok(builtin_generic_machine())
        } else {
            Err(CommandError::UnknownMachine {
                machine_id: fallback_id.to_string(),
            })
        }
    })
}

/// Collects `(setup_idx, op_indices)` for every operation across all setups referencing any tool
/// ID in `tool_ids` (as primary `op.tool_id` OR V-Carve `clearing_tool_id`).
fn collect_ops_referencing_tools(
    doc: &ProjectDocument,
    tool_ids: &BTreeSet<ToolId>,
) -> Vec<(usize, Vec<usize>)> {
    let mut out = Vec::new();
    for (setup_idx, setup) in doc.setups.iter().enumerate() {
        let mut op_indices = Vec::new();
        for (op_idx, op) in setup.operations.iter().enumerate() {
            let primary_hit = op
                .tool_id
                .as_ref()
                .is_some_and(|tid| tool_ids.contains(tid));
            let clearing_hit = op
                .clearing_tool_id()
                .is_some_and(|ctid| tool_ids.contains(ctid));
            if primary_hit || clearing_hit {
                op_indices.push(op_idx);
            }
        }
        if !op_indices.is_empty() {
            out.push((setup_idx, op_indices));
        }
    }
    out
}

/// Applies matching material presets across BOTH primary `op.tool_id` AND V-Carve
/// `clearing_tool_id` (regardless of whether `clearing_preset_id` was previously `Some` or `None`),
/// and propagates Rest Machining + transitive carryover dirtying.
///
/// When `material_changed` is `true`, operations already bound to [`chip_tools::AUTO_MATERIAL_PRESET_ID`]
/// (primary or V-Carve clearing) are also invalidated because their dynamically derived feeds/speeds
/// depend on `doc.workpiece_material`.
fn apply_matching_presets_with_invalidation(
    doc: &mut ProjectDocument,
    material_changed: bool,
) -> (usize, Vec<String>, Vec<String>) {
    let material = doc.effective_workpiece_material();
    let tools_by_id: BTreeMap<ToolId, usize> = doc
        .tools
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.clone(), i))
        .collect();

    let mut updated_count = 0usize;
    let mut affected_by_setup: Vec<(usize, Vec<usize>)> = Vec::new();

    for (setup_idx, setup) in doc.setups.iter_mut().enumerate() {
        let mut setup_changed_ops = Vec::new();
        for (op_idx, op) in setup.operations.iter_mut().enumerate() {
            let mut op_changed = false;
            let mut op_dirty = false;
            if let Some(tid) = op.tool_id.as_ref()
                && let Some(&t_idx) = tools_by_id.get(tid)
            {
                if let Some(target_pid) = recommend_preset_for_material(
                    &doc.tools[t_idx],
                    op.preset_id.as_deref(),
                    &material,
                ) && op.preset_id.as_deref() != Some(target_pid.as_str())
                {
                    op.preset_id = Some(target_pid);
                    op_changed = true;
                    op_dirty = true;
                } else if material_changed
                    && chip_tools::is_auto_material_preset_id(op.preset_id.as_deref())
                {
                    op_dirty = true;
                }
            }
            if let Some(StrategyParams::VCarve(vp)) = &mut op.strategy
                && let Some(ctid) = vp.clearing_tool_id.as_ref()
                && let Some(&ct_idx) = tools_by_id.get(ctid)
            {
                if let Some(target_pid) = recommend_preset_for_material(
                    &doc.tools[ct_idx],
                    vp.clearing_preset_id.as_deref(),
                    &material,
                ) && vp.clearing_preset_id.as_deref() != Some(target_pid.as_str())
                {
                    vp.clearing_preset_id = Some(target_pid);
                    op_changed = true;
                    op_dirty = true;
                } else if material_changed
                    && chip_tools::is_auto_material_preset_id(vp.clearing_preset_id.as_deref())
                {
                    op_dirty = true;
                }
            }
            if op_changed {
                updated_count += 1;
            }
            if op_dirty {
                setup_changed_ops.push(op_idx);
            }
        }
        if !setup_changed_ops.is_empty() {
            affected_by_setup.push((setup_idx, setup_changed_ops));
        }
    }

    let (inv_setups, inv_ops) = mark_ops_dirty_with_rest_and_carryover(doc, &affected_by_setup);
    (updated_count, inv_setups, inv_ops)
}

fn snapshot_rotary_chuck_dims(doc: &ProjectDocument) -> Vec<(f64, f64)> {
    doc.setups
        .iter()
        .map(|s| {
            (
                s.rotary.chuck_diameter.value_mm,
                s.rotary.chuck_length.value_mm,
            )
        })
        .collect()
}

fn dirty_rotary_changed_setups(
    doc: &mut ProjectDocument,
    before_dims: &[(f64, f64)],
    inv_setups: &mut Vec<String>,
    inv_ops: &mut Vec<String>,
) {
    let mut changed_setup_indices = Vec::new();
    for (idx, (before_d, before_l)) in before_dims.iter().enumerate() {
        if let Some(setup) = doc.setups.get(idx)
            && ((setup.rotary.chuck_diameter.value_mm - before_d).abs() > 1e-9
                || (setup.rotary.chuck_length.value_mm - before_l).abs() > 1e-9)
        {
            changed_setup_indices.push(idx);
        }
    }
    for s_idx in changed_setup_indices {
        let (s_ids, o_ids) = doc.mark_setup_and_carryover_dependents_dirty_returning_ids(s_idx);
        merge_unique_ids(inv_setups, s_ids);
        merge_unique_ids(inv_ops, o_ids);
    }
}

pub(crate) fn handle_update_project_properties(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: UpdateProjectPropertiesArgs,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    if args.name.is_none()
        && args.display_units.is_none()
        && args.workpiece_material.is_none()
        && args.machine_id.is_none()
        && args.machine_file.is_none()
        && args.machine_definition.is_none()
        && !args.sync_setups
        && !args.apply_matching_presets
    {
        return Err(CommandError::EmptyUpdate {
            command: "UpdateProjectProperties",
        });
    }

    let explicit_machine_ref = match (args.machine_id.as_deref(), args.machine_file.as_deref()) {
        (Some(id), Some(file)) => {
            return Err(CommandError::ProfileRef(
                chip_tools::ProfileRefError::AmbiguousMachineReference {
                    preset_id: id.to_string(),
                    file_path: file.to_string(),
                },
            ));
        }
        (Some(id), None) => {
            let trimmed = validate_trimmed_id(id, "machine")?;
            Some(chip_tools::MachineRef::preset_id(&trimmed)?)
        }
        (None, Some(file)) => Some(chip_tools::MachineRef::file(file)?),
        (None, None) => None,
    };

    let validated_name = args
        .name
        .map(|n| validate_trimmed_name(&n, "project"))
        .transpose()?;
    let validated_material = args
        .workpiece_material
        .as_ref()
        .map(validate_material_selection)
        .transpose()?;

    let resolved_machine: Option<(MachineDefinition, chip_tools::MachineRef)> = if let Some(mref) =
        explicit_machine_ref
    {
        let def = match (&mref, args.machine_definition.as_deref()) {
                (_, Some(explicit_def)) => {
                    explicit_def
                        .validate()
                        .map_err(|e| CommandError::InvalidProperty {
                            field: "machine_definition",
                            reason: e.to_string(),
                        })?;
                    if let chip_tools::MachineRef::PresetId(ref id) = mref
                        && !explicit_def.id.eq_ignore_ascii_case(id)
                    {
                        return Err(CommandError::InvalidProperty {
                            field: "machine_id",
                            reason: format!(
                                "requested machine_id '{id}' does not match provided machine_definition '{}'",
                                explicit_def.id
                            ),
                        });
                    }
                    explicit_def.clone()
                }
                (chip_tools::MachineRef::PresetId(id), None) => resolve_target_machine(
                    Some(id),
                    None,
                    doc.effective_machine_id(),
                    ctx,
                )?,
                (chip_tools::MachineRef::File(_), None) => {
                    crate::profile_resolution::resolve_machine_ref_in(
                        &mref,
                        ctx.project_dir,
                        None,
                        false,
                    )
                    .map_err(|e| match e {
                        crate::profile_resolution::ProfileResolutionError::ProfileRef(pr) => {
                            CommandError::ProfileRef(pr)
                        }
                        crate::profile_resolution::ProfileResolutionError::MissingExternalProfileFile {
                            kind,
                            path,
                            ..
                        } => CommandError::MissingExternalProfileFile { kind, path },
                        other => CommandError::InvalidProperty {
                            field: "machine_file",
                            reason: other.to_string(),
                        },
                    })?
                    .machine
                }
            };
        Some((def, mref))
    } else if args.machine_definition.is_some() || args.sync_setups {
        let def = resolve_target_machine(
            None,
            args.machine_definition.as_deref(),
            doc.effective_machine_id(),
            ctx,
        )?;
        let mref = doc
            .machine_ref()?
            .unwrap_or_else(|| chip_tools::MachineRef::PresetId(def.id.clone()));
        Some((def, mref))
    } else {
        None
    };

    let mut candidate = doc.clone();
    let mut inv_setups = Vec::new();
    let mut inv_ops = Vec::new();

    if let Some(name) = validated_name {
        candidate.project_name = name;
    }

    let units_changed = args
        .display_units
        .is_some_and(|u| u != candidate.display_units);
    if let Some(units) = args.display_units {
        candidate.display_units = units;
    }

    if let Some(mat) = validated_material {
        candidate.workpiece_material = Some(mat);
    }

    let mut setups_synced = false;
    if let Some((machine, machine_ref)) = resolved_machine {
        let before_dims = snapshot_rotary_chuck_dims(&candidate);
        let before_posts: Vec<(String, Option<String>)> = candidate
            .setups
            .iter()
            .map(|s| (s.post_profile.clone(), s.post_profile_file.clone()))
            .collect();
        candidate.apply_machine_defaults_with_ref(&machine, machine_ref, args.sync_setups);
        if args.sync_setups {
            let after_posts: Vec<(String, Option<String>)> = candidate
                .setups
                .iter()
                .map(|s| (s.post_profile.clone(), s.post_profile_file.clone()))
                .collect();
            let after_dims = snapshot_rotary_chuck_dims(&candidate);
            setups_synced = before_posts != after_posts || before_dims != after_dims;
            dirty_rotary_changed_setups(
                &mut candidate,
                &before_dims,
                &mut inv_setups,
                &mut inv_ops,
            );
        }
    }

    let mut sketches_reevaluated = false;
    if units_changed && !candidate.sketches.is_empty() {
        let (sk_setups, sk_ops) = reevaluate_all_sketches_and_dirty(&mut candidate, ctx);
        sketches_reevaluated = true;
        merge_unique_ids(&mut inv_setups, sk_setups);
        merge_unique_ids(&mut inv_ops, sk_ops);
    }

    let material_changed =
        candidate.effective_workpiece_material().id != doc.effective_workpiece_material().id;
    let presets_updated = if args.apply_matching_presets {
        let (count, p_setups, p_ops) =
            apply_matching_presets_with_invalidation(&mut candidate, material_changed);
        merge_unique_ids(&mut inv_setups, p_setups);
        merge_unique_ids(&mut inv_ops, p_ops);
        count
    } else {
        0
    };

    if candidate == *doc {
        return Ok(CommandOutcome::ProjectPropertiesUpdated {
            changed: false,
            setups_synced: false,
            presets_updated: 0,
            sketches_reevaluated: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = args
        .undo_label
        .unwrap_or_else(|| "Update Project Properties".to_string());
    history.record_before_edit(label, args.undo_coalesce_key.as_deref(), doc);
    *doc = candidate;

    Ok(CommandOutcome::ProjectPropertiesUpdated {
        changed: true,
        setups_synced,
        presets_updated,
        sketches_reevaluated,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_apply_matching_material_presets(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    workpiece_material: Option<ProjectMaterialSelection>,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    let validated_mat = workpiece_material
        .as_ref()
        .map(validate_material_selection)
        .transpose()?;

    let before_mat_id = doc.effective_workpiece_material().id;
    let mut candidate = doc.clone();
    if let Some(mat) = validated_mat {
        candidate.workpiece_material = Some(mat);
    }
    let effective = candidate.effective_workpiece_material();
    let material_changed = effective.id != before_mat_id;
    let (updated_op_count, inv_setups, inv_ops) =
        apply_matching_presets_with_invalidation(&mut candidate, material_changed);

    if candidate == *doc {
        return Ok(CommandOutcome::MaterialPresetsApplied {
            material_id: effective.id,
            material_name: effective.name,
            updated_op_count: 0,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label.unwrap_or_else(|| "Apply Matching Material Presets".to_string());
    history.record_before_edit(label, None, doc);
    *doc = candidate;

    Ok(CommandOutcome::MaterialPresetsApplied {
        material_id: effective.id,
        material_name: effective.name,
        updated_op_count,
        changed: true,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_swap_project_machine(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: SwapProjectMachineArgs,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    let (target_machine, target_ref) = match args.target_machine_file {
        Some(file_path) => {
            if !args.target_machine_id.trim().is_empty() {
                return Err(CommandError::ProfileRef(
                    chip_tools::ProfileRefError::AmbiguousMachineReference {
                        preset_id: args.target_machine_id,
                        file_path,
                    },
                ));
            }
            let mref = chip_tools::MachineRef::file(&file_path)?;
            let def = if let Some(explicit_def) = args.target_machine_definition.as_deref() {
                explicit_def
                    .validate()
                    .map_err(|e| CommandError::InvalidProperty {
                        field: "target_machine_definition",
                        reason: e.to_string(),
                    })?;
                explicit_def.clone()
            } else {
                crate::profile_resolution::resolve_machine_ref_in(
                    &mref,
                    ctx.project_dir,
                    None,
                    false,
                )
                .map_err(|e| {
                    match e {
                    crate::profile_resolution::ProfileResolutionError::ProfileRef(pr) => {
                        CommandError::ProfileRef(pr)
                    }
                    crate::profile_resolution::ProfileResolutionError::MissingExternalProfileFile {
                        kind,
                        path,
                        ..
                    } => CommandError::MissingExternalProfileFile { kind, path },
                    other => CommandError::InvalidProperty {
                        field: "target_machine_file",
                        reason: other.to_string(),
                    },
                }
                })?
                .machine
            };
            (def, mref)
        }
        None => {
            let def = resolve_target_machine(
                Some(&args.target_machine_id),
                args.target_machine_definition.as_deref(),
                doc.effective_machine_id(),
                ctx,
            )?;
            let mref = chip_tools::MachineRef::PresetId(def.id.clone());
            (def, mref)
        }
    };

    // Pre-validate every swap choice & replacement tool before mutating or recording Undo.
    let mut resolved_replacements: BTreeMap<ToolId, Tool> = BTreeMap::new();
    for (old_id, choice) in &args.choices {
        let trimmed_old = old_id.0.trim();
        if trimmed_old.is_empty() {
            return Err(CommandError::InvalidSwapChoice {
                tool_id: old_id.0.clone(),
                reason: "source tool ID must not be empty".to_string(),
            });
        }
        if doc.tool(old_id).is_none() {
            return Err(CommandError::ToolNotFound {
                tool_id: old_id.0.clone(),
            });
        }
        match choice {
            SwapToolChoice::KeepExisting => {}
            SwapToolChoice::ReplaceWith { tool } => {
                let normalized = validate_and_normalize_tool(tool)?;
                resolved_replacements.insert(old_id.clone(), normalized);
            }
            SwapToolChoice::ReplaceWithId {
                replacement_tool_id,
            } => {
                let trimmed_rep = replacement_tool_id.0.trim();
                if trimmed_rep.is_empty() {
                    return Err(CommandError::InvalidSwapChoice {
                        tool_id: old_id.0.clone(),
                        reason: "replacement tool ID must not be empty".to_string(),
                    });
                }
                let found = target_machine
                    .tools
                    .iter()
                    .find(|t| t.id.0 == trimmed_rep)
                    .or_else(|| {
                        ctx.tool_library
                            .and_then(|lib| lib.tools.iter().find(|t| t.id.0 == trimmed_rep))
                    })
                    .cloned()
                    .ok_or_else(|| CommandError::ToolNotFound {
                        tool_id: trimmed_rep.to_string(),
                    })?;
                let normalized = validate_and_normalize_tool(&found)?;
                resolved_replacements.insert(old_id.clone(), normalized);
            }
        }
    }

    let mut candidate = doc.clone();
    let before_dims = snapshot_rotary_chuck_dims(&candidate);
    candidate.apply_machine_defaults_with_ref(&target_machine, target_ref, args.sync_setups);

    for new_tool in resolved_replacements.values() {
        if let Some(existing) = candidate.tool_mut(&new_tool.id) {
            *existing = new_tool.clone();
        } else {
            candidate.tools.push(new_tool.clone());
        }
    }

    let material = candidate.effective_workpiece_material();
    let mut updated_operation_count = 0usize;
    let mut affected_by_setup: Vec<(usize, Vec<usize>)> = Vec::new();

    if !resolved_replacements.is_empty() {
        for (setup_idx, setup) in candidate.setups.iter_mut().enumerate() {
            let mut changed_ops = Vec::new();
            for (op_idx, op) in setup.operations.iter_mut().enumerate() {
                let mut op_changed = false;
                if let Some(old_tid) = op.tool_id.clone()
                    && let Some(new_tool) = resolved_replacements.get(&old_tid)
                {
                    if new_tool.id != old_tid {
                        op.tool_id = Some(new_tool.id.clone());
                        op.preset_id = Some(initial_preset_id_for_material(new_tool, &material));
                        op.feed_overrides.clear_all();
                        op_changed = true;
                    } else {
                        op_changed = true;
                    }
                }
                if let Some(StrategyParams::VCarve(vp)) = &mut op.strategy
                    && let Some(old_ctid) = vp.clearing_tool_id.clone()
                    && let Some(new_tool) = resolved_replacements.get(&old_ctid)
                {
                    if new_tool.id != old_ctid {
                        vp.clearing_tool_id = Some(new_tool.id.clone());
                        vp.clearing_preset_id =
                            Some(initial_preset_id_for_material(new_tool, &material));
                        op_changed = true;
                    } else {
                        op_changed = true;
                    }
                }
                if op_changed {
                    changed_ops.push(op_idx);
                    updated_operation_count += 1;
                }
            }
            if !changed_ops.is_empty() {
                affected_by_setup.push((setup_idx, changed_ops));
            }
        }
    }

    let (mut inv_setups, mut inv_ops) =
        mark_ops_dirty_with_rest_and_carryover(&mut candidate, &affected_by_setup);
    if args.sync_setups {
        dirty_rotary_changed_setups(&mut candidate, &before_dims, &mut inv_setups, &mut inv_ops);
    }

    let pruned_tool_ids = if args.prune_unused {
        let unused = candidate.unused_tool_ids();
        let _ = candidate.prune_unused_tools();
        unused
    } else {
        Vec::new()
    };
    candidate.sort_tools_deterministically();

    let summary = MachineToolSwapSummary {
        replaced_tool_count: resolved_replacements.len(),
        updated_operation_count,
        pruned_unused_count: pruned_tool_ids.len(),
    };

    let label = args
        .undo_label
        .unwrap_or_else(|| "Swap Project Machine".to_string());
    history.record_before_edit(label, None, doc);
    *doc = candidate;

    Ok(CommandOutcome::ProjectMachineSwapped {
        target_machine_id: target_machine.id,
        target_machine_name: target_machine.name,
        summary,
        pruned_tool_ids,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_add_project_tool(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    tool: Tool,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    let normalized = validate_and_normalize_tool(&tool)?;
    if doc.tool(&normalized.id).is_some() {
        return Err(CommandError::DuplicateId {
            entity: "tool",
            id: normalized.id.0,
        });
    }

    let tool_id = normalized.id.clone();
    let tool_name = normalized.name.clone();
    let label = undo_label.unwrap_or_else(|| format!("Add Project Tool '{}'", tool_name));
    history.record_before_edit(label, None, doc);
    doc.tools.push(normalized);
    doc.sort_tools_deterministically();

    Ok(CommandOutcome::ProjectToolAdded {
        tool_id,
        tool_name,
        tool_count: doc.tools.len(),
    })
}

pub(crate) fn handle_update_project_tool(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    tool_id: ToolId,
    tool: Tool,
    undo_label: Option<String>,
    undo_coalesce_key: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    let idx = doc
        .tools
        .iter()
        .position(|t| t.id == tool_id)
        .ok_or_else(|| CommandError::ToolNotFound {
            tool_id: tool_id.0.clone(),
        })?;

    let normalized = validate_and_normalize_tool(&tool)?;
    if normalized.id != tool_id
        && doc
            .tools
            .iter()
            .enumerate()
            .any(|(i, t)| i != idx && t.id == normalized.id)
    {
        return Err(CommandError::DuplicateId {
            entity: "tool",
            id: normalized.id.0,
        });
    }

    if doc.tools[idx] == normalized {
        return Ok(CommandOutcome::ProjectToolUpdated {
            tool_id: tool_id.clone(),
            new_tool_id: tool_id,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let new_tool_id = normalized.id.clone();
    let label = undo_label.unwrap_or_else(|| format!("Update Project Tool '{}'", normalized.name));
    history.record_before_edit(label, undo_coalesce_key.as_deref(), doc);
    doc.tools[idx] = normalized;
    doc.sort_tools_deterministically();

    // Update any operation primary or V-Carve clearing references if the tool ID was renamed.
    if new_tool_id != tool_id {
        for setup in &mut doc.setups {
            for op in &mut setup.operations {
                if op.tool_id.as_ref() == Some(&tool_id) {
                    op.tool_id = Some(new_tool_id.clone());
                }
                if let Some(StrategyParams::VCarve(vp)) = &mut op.strategy
                    && vp.clearing_tool_id.as_ref() == Some(&tool_id)
                {
                    vp.clearing_tool_id = Some(new_tool_id.clone());
                }
            }
        }
    }

    let mut targets = BTreeSet::new();
    targets.insert(new_tool_id.clone());
    let affected = collect_ops_referencing_tools(doc, &targets);
    let (inv_setups, inv_ops) = mark_ops_dirty_with_rest_and_carryover(doc, &affected);

    Ok(CommandOutcome::ProjectToolUpdated {
        tool_id,
        new_tool_id,
        changed: true,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_duplicate_project_tool(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    tool_id: ToolId,
    new_id: Option<ToolId>,
    new_name: Option<String>,
    new_tool_number: Option<u32>,
) -> Result<CommandOutcome, CommandError> {
    let source = doc
        .tool(&tool_id)
        .cloned()
        .ok_or_else(|| CommandError::ToolNotFound {
            tool_id: tool_id.0.clone(),
        })?;

    let target_num = new_tool_number.unwrap_or_else(|| {
        doc.tools
            .iter()
            .map(|t| t.tool_number)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    });

    let target_id = if let Some(explicit_id) = new_id {
        let trimmed = validate_trimmed_id(&explicit_id.0, "tool")?;
        let tid = ToolId(trimmed);
        if doc.tool(&tid).is_some() {
            return Err(CommandError::DuplicateId {
                entity: "tool",
                id: tid.0,
            });
        }
        tid
    } else {
        let mut n = 2usize;
        loop {
            let cand = ToolId(format!("{}_copy_{n}", source.id.0));
            if doc.tool(&cand).is_none() {
                break cand;
            }
            n += 1;
        }
    };

    let target_name = if let Some(explicit_name) = new_name {
        validate_trimmed_name(&explicit_name, "tool")?
    } else {
        format!("{} (Copy)", source.name)
    };

    let mut copy = source;
    copy.id = target_id.clone();
    copy.name = target_name.clone();
    copy.tool_number = target_num;
    copy.length_offset_number = target_num;
    copy.diameter_offset_number = target_num;

    history.record_before_edit("Duplicate Project Tool", None, doc);
    doc.tools.push(copy);
    doc.sort_tools_deterministically();

    Ok(CommandOutcome::ProjectToolDuplicated {
        source_tool_id: tool_id,
        new_tool_id: target_id,
        new_name: target_name,
        new_tool_number: target_num,
        tool_count: doc.tools.len(),
    })
}

pub(crate) fn handle_remove_project_tool(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    tool_id: ToolId,
    force: bool,
) -> Result<CommandOutcome, CommandError> {
    if doc.tool(&tool_id).is_none() {
        return Err(CommandError::ToolNotFound { tool_id: tool_id.0 });
    }

    let usage_map = doc.tool_usage_map();
    let usages = usage_map.get(&tool_id);
    if let Some(refs) = usages
        && !refs.is_empty()
        && !force
    {
        return Err(CommandError::ToolInUse {
            tool_id: tool_id.0,
            op_count: refs.len(),
            includes_clearing_ref: refs.iter().any(|u| u.is_clearing_tool),
        });
    }

    history.record_before_edit("Remove Project Tool", None, doc);

    let mut detached_op_ids = Vec::new();
    let mut affected_by_setup: Vec<(usize, Vec<usize>)> = Vec::new();
    if force {
        for (setup_idx, setup) in doc.setups.iter_mut().enumerate() {
            let mut setup_ops = Vec::new();
            for (op_idx, op) in setup.operations.iter_mut().enumerate() {
                let mut detached = false;
                if op.tool_id.as_ref() == Some(&tool_id) {
                    op.tool_id = None;
                    op.preset_id = None;
                    detached = true;
                }
                if let Some(StrategyParams::VCarve(vp)) = &mut op.strategy
                    && vp.clearing_tool_id.as_ref() == Some(&tool_id)
                {
                    vp.clearing_tool_id = None;
                    vp.clearing_preset_id = None;
                    detached = true;
                }
                if detached {
                    setup_ops.push(op_idx);
                    if !detached_op_ids.iter().any(|id| id == &op.id) {
                        detached_op_ids.push(op.id.clone());
                    }
                }
            }
            if !setup_ops.is_empty() {
                affected_by_setup.push((setup_idx, setup_ops));
            }
        }
    }

    doc.tools.retain(|t| t.id != tool_id);
    let (inv_setups, inv_ops) = mark_ops_dirty_with_rest_and_carryover(doc, &affected_by_setup);

    Ok(CommandOutcome::ProjectToolRemoved {
        tool_id,
        detached_op_ids,
        remaining_tools: doc.tools.len(),
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_prune_unused_project_tools(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    let unused = doc.unused_tool_ids();
    if unused.is_empty() {
        return Ok(CommandOutcome::UnusedProjectToolsPruned {
            removed_tool_ids: Vec::new(),
            remaining_tools: doc.tools.len(),
        });
    }

    let label = undo_label.unwrap_or_else(|| "Prune Unused Project Tools".to_string());
    history.record_before_edit(label, None, doc);
    let _ = doc.prune_unused_tools();

    Ok(CommandOutcome::UnusedProjectToolsPruned {
        removed_tool_ids: unused,
        remaining_tools: doc.tools.len(),
    })
}

pub(crate) fn handle_sync_project_tools(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    tools: Vec<Tool>,
    overwrite_existing: bool,
    prune_unused: bool,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    // Pre-validate every incoming tool and reject duplicate IDs within the batch before mutating.
    let mut normalized_tools = Vec::with_capacity(tools.len());
    let mut seen_ids = BTreeSet::new();
    for raw in &tools {
        let norm = validate_and_normalize_tool(raw)?;
        if !seen_ids.insert(norm.id.clone()) {
            return Err(CommandError::DuplicateId {
                entity: "tool",
                id: norm.id.0,
            });
        }
        normalized_tools.push(norm);
    }

    let mut candidate = doc.clone();
    let mut added_ids = Vec::new();
    let mut updated_ids = Vec::new();
    let mut updated_set = BTreeSet::new();

    for incoming in normalized_tools {
        if let Some(existing) = candidate.tool_mut(&incoming.id) {
            if overwrite_existing && *existing != incoming {
                *existing = incoming.clone();
                updated_set.insert(incoming.id.clone());
                updated_ids.push(incoming.id);
            }
        } else {
            added_ids.push(incoming.id.clone());
            candidate.tools.push(incoming);
        }
    }

    let pruned_ids = if prune_unused {
        let unused = candidate.unused_tool_ids();
        let _ = candidate.prune_unused_tools();
        unused
    } else {
        Vec::new()
    };
    candidate.sort_tools_deterministically();

    let affected = if updated_set.is_empty() {
        Vec::new()
    } else {
        collect_ops_referencing_tools(&candidate, &updated_set)
    };
    let (inv_setups, inv_ops) = mark_ops_dirty_with_rest_and_carryover(&mut candidate, &affected);

    if added_ids.is_empty() && updated_ids.is_empty() && pruned_ids.is_empty() {
        return Ok(CommandOutcome::ProjectToolsSynced {
            added_ids,
            updated_ids,
            pruned_ids,
            tool_count: doc.tools.len(),
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label.unwrap_or_else(|| "Sync Project Tools".to_string());
    history.record_before_edit(label, None, doc);
    *doc = candidate;

    Ok(CommandOutcome::ProjectToolsSynced {
        added_ids,
        updated_ids,
        pruned_ids,
        tool_count: doc.tools.len(),
        changed: true,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_upsert_project_tool_preset(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    tool_id: ToolId,
    preset: CuttingPreset,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    let t_idx = doc
        .tools
        .iter()
        .position(|t| t.id == tool_id)
        .ok_or_else(|| CommandError::ToolNotFound {
            tool_id: tool_id.0.clone(),
        })?;

    let normalized = validate_cutting_preset(&preset)?;
    let preset_id = normalized.id.clone();

    let existing_pos = doc.tools[t_idx]
        .presets
        .iter()
        .position(|p| p.id == preset_id);
    if let Some(p_idx) = existing_pos
        && doc.tools[t_idx].presets[p_idx] == normalized
    {
        return Ok(CommandOutcome::ProjectToolPresetUpserted {
            tool_id,
            preset_id,
            created: false,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let created = existing_pos.is_none();
    let label = undo_label.unwrap_or_else(|| {
        if created {
            format!("Add Cutting Preset '{preset_id}'")
        } else {
            format!("Update Cutting Preset '{preset_id}'")
        }
    });
    history.record_before_edit(label, None, doc);

    if let Some(p_idx) = existing_pos {
        doc.tools[t_idx].presets[p_idx] = normalized;
    } else {
        doc.tools[t_idx].presets.push(normalized);
    }

    let mut targets = BTreeSet::new();
    targets.insert(tool_id.clone());
    let affected = collect_ops_referencing_tools(doc, &targets);
    let (inv_setups, inv_ops) = mark_ops_dirty_with_rest_and_carryover(doc, &affected);

    Ok(CommandOutcome::ProjectToolPresetUpserted {
        tool_id,
        preset_id,
        created,
        changed: true,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_remove_project_tool_preset(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    tool_id: ToolId,
    preset_id: String,
) -> Result<CommandOutcome, CommandError> {
    let t_idx = doc
        .tools
        .iter()
        .position(|t| t.id == tool_id)
        .ok_or_else(|| CommandError::ToolNotFound {
            tool_id: tool_id.0.clone(),
        })?;

    let trimmed_pid = validate_trimmed_id(&preset_id, "cutting preset")?;
    let p_idx = doc.tools[t_idx]
        .presets
        .iter()
        .position(|p| p.id == trimmed_pid)
        .ok_or_else(|| CommandError::PresetNotFound {
            tool_id: tool_id.0.clone(),
            preset_id: trimmed_pid.clone(),
        })?;

    history.record_before_edit(format!("Remove Cutting Preset '{trimmed_pid}'"), None, doc);
    doc.tools[t_idx].presets.remove(p_idx);

    let mut affected_by_setup: Vec<(usize, Vec<usize>)> = Vec::new();
    for (setup_idx, setup) in doc.setups.iter_mut().enumerate() {
        let mut setup_ops = Vec::new();
        for (op_idx, op) in setup.operations.iter_mut().enumerate() {
            let mut hit = false;
            if op.tool_id.as_ref() == Some(&tool_id) {
                if op.preset_id.as_deref() == Some(trimmed_pid.as_str()) {
                    op.preset_id = None;
                    hit = true;
                } else if op.preset_id.is_none() {
                    // Operation falls back to the tool's default preset, which may have shifted.
                    hit = true;
                }
            }
            if let Some(StrategyParams::VCarve(vp)) = &mut op.strategy
                && vp.clearing_tool_id.as_ref() == Some(&tool_id)
            {
                if vp.clearing_preset_id.as_deref() == Some(trimmed_pid.as_str()) {
                    vp.clearing_preset_id = None;
                    hit = true;
                } else if vp.clearing_preset_id.is_none() {
                    hit = true;
                }
            }
            if hit {
                setup_ops.push(op_idx);
            }
        }
        if !setup_ops.is_empty() {
            affected_by_setup.push((setup_idx, setup_ops));
        }
    }

    let (inv_setups, inv_ops) = mark_ops_dirty_with_rest_and_carryover(doc, &affected_by_setup);

    Ok(CommandOutcome::ProjectToolPresetRemoved {
        tool_id,
        preset_id: trimmed_pid,
        invalidated_setup_ids: inv_setups,
        invalidated_op_ids: inv_ops,
    })
}

pub(crate) fn handle_set_project_tools_file(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    tools_file: Option<String>,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    let validated = tools_file
        .as_deref()
        .map(chip_tools::validate_relative_tools_file_path)
        .transpose()?;
    if doc.tools_file == validated {
        return Ok(CommandOutcome::ProjectToolsFileUpdated {
            tools_file: validated,
            changed: false,
        });
    }
    let label = undo_label.unwrap_or_else(|| {
        if validated.is_some() {
            "Link Portable Tool Library File".to_string()
        } else {
            "Clear Portable Tool Library File".to_string()
        }
    });
    history.record_before_edit(label, None, doc);
    doc.tools_file = validated.clone();
    Ok(CommandOutcome::ProjectToolsFileUpdated {
        tools_file: validated,
        changed: true,
    })
}
