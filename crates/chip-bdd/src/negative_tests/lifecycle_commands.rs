//! Deterministic negative-assertion unit tests for every Phase 53 (`p53-m5`) `Then` verifier.

use chip_cam::{Operation, OperationKind, OperationStatus, Setup, WorkOffsetSlot};
use chip_project::ProjectDocument;

use crate::{
    driver::lifecycle_commands_types::{P53FaultRejectionObs, snapshot_setup_list},
    steps::{params::SetupLifecycleFault, setup_op_lifecycle_parity::*},
};

fn project_with_facing_op(status: OperationStatus) -> ProjectDocument {
    let mut proj = ProjectDocument::new("P53 Negative Test");
    let mut op = Operation::new("op_1", "Facing 1", OperationKind::Facing);
    op.runtime_status = status;
    proj.setups[0].operations.push(op);
    proj
}

#[test]
fn verify_project_setup_count_rejects_mismatch() {
    let proj = project_with_facing_op(OperationStatus::Clean);
    assert!(verify_project_setup_count(&proj, 1).is_ok());
    assert!(verify_project_setup_count(&proj, 2).is_err());
    assert!(verify_project_setup_count(&proj, 0).is_err());
}

#[test]
fn verify_distinct_work_offsets_rejects_collision_and_empty_project() {
    let mut proj = project_with_facing_op(OperationStatus::Clean);
    proj.setups
        .push(Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55));
    assert!(verify_distinct_work_offsets(&proj).is_ok());
    proj.setups
        .push(Setup::new("setup_3", "Setup 3", WorkOffsetSlot::G55));
    assert!(verify_distinct_work_offsets(&proj).is_err());
    proj.setups.clear();
    assert!(verify_distinct_work_offsets(&proj).is_err());
}

#[test]
fn verify_all_setup_ops_out_of_date_rejects_clean_and_empty_ops() {
    assert!(
        verify_all_setup_ops_out_of_date(
            &project_with_facing_op(OperationStatus::Dirty),
            0,
            "duplicated"
        )
        .is_ok()
    );
    assert!(
        verify_all_setup_ops_out_of_date(
            &project_with_facing_op(OperationStatus::Clean),
            0,
            "duplicated"
        )
        .is_err()
    );
    assert!(
        verify_all_setup_ops_out_of_date(&ProjectDocument::new("Empty Ops"), 0, "duplicated")
            .is_err()
    );
}

#[test]
fn verify_no_upstream_carryover_rejects_stale_pointer() {
    let mut proj = project_with_facing_op(OperationStatus::Dirty);
    assert!(verify_no_upstream_carryover(&proj, 0).is_ok());
    proj.setups[0].carryover_from_setup_id = Some("setup_removed".into());
    assert!(verify_no_upstream_carryover(&proj, 0).is_err());
}

#[test]
fn verify_setup_title_and_facing_clean_reject_defects() {
    let mut proj = project_with_facing_op(OperationStatus::Clean);
    proj.setups[0].name = "Op 42 Fixture".into();
    assert!(verify_setup_title(&proj, 0, "Op 42 Fixture").is_ok());
    assert!(verify_setup_title(&proj, 0, "Different Title").is_err());

    assert!(verify_facing_op_clean(&proj, 0).is_ok());
    proj.setups[0].operations[0].runtime_status = OperationStatus::Dirty;
    assert!(verify_facing_op_clean(&proj, 0).is_err());
}

#[test]
fn verify_rest_op_out_of_date_rejects_clean_and_missing_op() {
    let mut proj = project_with_facing_op(OperationStatus::Clean);
    let mut rest = Operation::new("op_rest", "2D Pocket Rest", OperationKind::Pocket2D);
    rest.runtime_status = OperationStatus::Dirty;
    proj.setups[0].operations.push(rest);

    assert!(verify_rest_op_out_of_date(&proj, 0, "op_rest").is_ok());
    assert!(verify_rest_op_out_of_date(&proj, 0, "op_nonexistent").is_err());
    proj.setups[0].operations[1].runtime_status = OperationStatus::Clean;
    assert!(verify_rest_op_out_of_date(&proj, 0, "op_rest").is_err());
}

#[test]
fn verify_fault_rejection_and_unchanged_list_reject_defects() {
    let proj = project_with_facing_op(OperationStatus::Clean);
    let snap = snapshot_setup_list(&proj);
    let ok = P53FaultRejectionObs {
        fault: SetupLifecycleFault::BlankSetupName,
        rejected: true,
        error_message: "setup name must not be empty".into(),
        setups_before: snap.clone(),
        setups_after: snap,
    };
    assert!(verify_fault_rejection(&ok, SetupLifecycleFault::RemovingLastSetup).is_err());
    assert_rejects_mutations!(
        fields: ok,
        |o| verify_fault_rejection(o, SetupLifecycleFault::BlankSetupName),
        [rejected = false, error_message = "something completely unrelated".into()]
    );
    assert_rejects_mutations!(
        ok,
        verify_setup_list_unchanged,
        [|o| o.setups_after[0].1 = "Corrupted Name".into()]
    );
}

#[test]
fn verify_setup_op_count_and_facing_active_reject_broken_undo() {
    let mut proj = project_with_facing_op(OperationStatus::Dirty);
    assert!(verify_setup_op_count(&proj, 0, 1).is_ok());
    assert!(verify_setup_op_count(&proj, 0, 2).is_err());
    assert!(verify_facing_op_active(&proj, 0, Some("op_1")).is_ok());
    proj.setups[0].operations[0].suppressed = true;
    assert!(verify_facing_op_active(&proj, 0, Some("op_1")).is_err());
}
