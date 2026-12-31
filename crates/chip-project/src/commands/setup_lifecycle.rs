//! Setup Lifecycle command handlers (`AddSetup`, `DuplicateSetup`, `RemoveSetup`, `ReorderSetup`,
//! `RenameSetup`).

use chip_cam::WorkOffsetSlot;

use crate::{
    commands::{
        CommandError, CommandOutcome, validate_optional_id, validate_optional_name,
        validate_setup_idx, validate_slot, validate_trimmed_name,
    },
    document::ProjectDocument,
    history::UndoHistory,
    mutations::{
        add_setup_in_project, duplicate_setup_in_project, move_setup_to_slot_in_project,
        remove_setup_in_project,
    },
};

pub(crate) fn handle_add_setup(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    name: Option<String>,
    work_offset: Option<WorkOffsetSlot>,
    explicit_id: Option<String>,
    post_profile: Option<String>,
    post_profile_file: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    let custom_name = validate_optional_name(name, "setup")?;
    let custom_id = validate_optional_id(explicit_id, "setup")?;
    if let Some(ref id) = custom_id
        && doc.setups.iter().any(|s| s.id == *id)
    {
        return Err(CommandError::DuplicateId {
            entity: "setup",
            id: id.clone(),
        });
    }
    let custom_post_ref = match (post_profile, post_profile_file) {
        (Some(id), Some(file)) => {
            return Err(CommandError::ProfileRef(
                chip_tools::ProfileRefError::AmbiguousPostReference {
                    context: "AddSetup".to_string(),
                    preset_id: id,
                    file_path: file,
                },
            ));
        }
        (Some(id), None) => {
            let trimmed = validate_trimmed_name(&id, "post profile")?;
            Some(chip_tools::PostProfileRef::preset_id(&trimmed)?)
        }
        (None, Some(file)) => Some(chip_tools::PostProfileRef::file(&file)?),
        (None, None) => None,
    };

    history.record_before_edit("Add Setup", None, doc);
    let (setup_idx, _) = add_setup_in_project(doc);
    if let Some(id) = custom_id {
        doc.setups[setup_idx].id = id;
    }
    if let Some(n) = custom_name {
        doc.setups[setup_idx].name = n;
    }
    if let Some(slot) = work_offset {
        doc.setups[setup_idx].wcs_slot = slot;
    }
    if let Some(post_ref) = custom_post_ref {
        doc.setups[setup_idx].set_post_profile_ref(post_ref)?;
    }
    let s = &doc.setups[setup_idx];
    Ok(CommandOutcome::SetupAdded {
        setup_idx,
        setup_id: s.id.clone(),
        wcs_slot: s.wcs_slot,
    })
}

pub(crate) fn handle_duplicate_setup(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    name: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    let setup_count = validate_setup_idx(doc, setup_idx)?;
    let custom_name = validate_optional_name(name, "setup")?;
    history.record_before_edit("Duplicate Setup", None, doc);
    let new_idx =
        duplicate_setup_in_project(doc, setup_idx).ok_or(CommandError::SetupOutOfRange {
            setup_idx,
            setup_count,
        })?;
    if let Some(n) = custom_name {
        doc.setups[new_idx].name = n;
    }
    let s = &doc.setups[new_idx];
    Ok(CommandOutcome::SetupDuplicated {
        source_idx: setup_idx,
        setup_idx: new_idx,
        setup_id: s.id.clone(),
        wcs_slot: s.wcs_slot,
    })
}

pub(crate) fn handle_remove_setup(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
) -> Result<CommandOutcome, CommandError> {
    let setup_count = validate_setup_idx(doc, setup_idx)?;
    if setup_count <= 1 {
        return Err(CommandError::LastSetupCannotBeRemoved);
    }
    history.record_before_edit("Delete Setup", None, doc);
    let info =
        remove_setup_in_project(doc, setup_idx).ok_or(CommandError::LastSetupCannotBeRemoved)?;
    Ok(CommandOutcome::SetupRemoved {
        removed_id: info.removed_id,
        removed_name: info.removed_name,
        cleared_carryover_setup_ids: info.cleared_carryover_setup_ids,
        remaining_setups: info.remaining_setups,
    })
}

pub(crate) fn handle_reorder_setup(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    from_idx: usize,
    to_slot: usize,
) -> Result<CommandOutcome, CommandError> {
    let setup_count = validate_setup_idx(doc, from_idx)?;
    validate_slot(to_slot, setup_count)?;
    if to_slot == from_idx || to_slot == from_idx + 1 {
        return Ok(CommandOutcome::SetupReordered {
            from_idx,
            to_idx: from_idx,
            changed: false,
            invalidated_setup_ids: Vec::new(),
        });
    }
    history.record_before_edit("Reorder Setup", None, doc);
    let (to_idx, invalidated_setup_ids) = move_setup_to_slot_in_project(doc, from_idx, to_slot)
        .ok_or(CommandError::SlotOutOfRange {
            slot: to_slot,
            max_slot: setup_count,
        })?;
    Ok(CommandOutcome::SetupReordered {
        from_idx,
        to_idx,
        changed: true,
        invalidated_setup_ids,
    })
}

pub(crate) fn handle_rename_setup(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    name: String,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let new_name = validate_trimmed_name(&name, "setup")?;
    let old_name = doc.setups[setup_idx].name.clone();
    let setup_id = doc.setups[setup_idx].id.clone();
    if old_name == new_name {
        return Ok(CommandOutcome::SetupRenamed {
            setup_idx,
            setup_id,
            old_name,
            new_name,
            changed: false,
        });
    }
    history.record_before_edit("Rename Setup", None, doc);
    doc.setups[setup_idx].name = new_name.clone();
    Ok(CommandOutcome::SetupRenamed {
        setup_idx,
        setup_id,
        old_name,
        new_name,
        changed: true,
    })
}
