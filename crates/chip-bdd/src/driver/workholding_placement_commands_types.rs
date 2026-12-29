//! Driver-neutral request, outcome, snapshot, and world-state DTOs for Phase 56 Workholding,
//! Fixture Plate Hardware, Wizards, Part Placements, Patterns, and Sheet Nesting Command Parity
//! (`D4` & `D5`).

use chip_cam::{FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, SetupPartPlacement};
use chip_project::ProjectDocument;

use crate::steps::params::{
    PlacementFault, PlateHardwareFault, WorkholdingFixtureFault, WorkholdingWizardKind,
};

/// Snapshot of a modular fixture plate's pins and clamps used to prove rejected plate hardware
/// requests leave the plate completely unchanged.
#[derive(Debug, Clone, PartialEq)]
pub struct PlateHardwareSnapshot {
    pub pins: Vec<FixturePlatePin>,
    pub clamps: Vec<FixturePlateClamp>,
}

impl PlateHardwareSnapshot {
    /// Extracts the pins and clamps from `project.setups[setup_idx].fixtures[fixture_idx]`.
    #[must_use]
    pub fn from_project(project: &ProjectDocument, setup_idx: usize, fixture_idx: usize) -> Self {
        let Some(fix) = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.fixtures.get(fixture_idx))
        else {
            return Self {
                pins: Vec::new(),
                clamps: Vec::new(),
            };
        };
        match &fix.kind {
            FixtureKind::FixturePlate { pins, clamps, .. } => Self {
                pins: pins.clone(),
                clamps: clamps.clone(),
            },
            _ => Self {
                pins: Vec::new(),
                clamps: Vec::new(),
            },
        }
    }
}

/// Observation returned after submitting an invalid single-fault D4 workholding fixture request.
#[derive(Debug, Clone, PartialEq)]
pub struct P56FixtureFaultObs {
    pub fault: WorkholdingFixtureFault,
    pub rejected: bool,
    pub error_message: String,
    pub before: Vec<FixtureBody>,
    pub after: Vec<FixtureBody>,
}

/// Observation returned after submitting an invalid single-fault D4 fixture plate hardware request.
#[derive(Debug, Clone, PartialEq)]
pub struct P56PlateFaultObs {
    pub fault: PlateHardwareFault,
    pub rejected: bool,
    pub error_message: String,
    pub before: PlateHardwareSnapshot,
    pub after: PlateHardwareSnapshot,
}

/// Observation returned after submitting an invalid single-fault D5 part placement / nesting request.
#[derive(Debug, Clone, PartialEq)]
pub struct P56PlacementFaultObs {
    pub fault: PlacementFault,
    pub rejected: bool,
    pub error_message: String,
    pub before: Vec<SetupPartPlacement>,
    pub after: Vec<SetupPartPlacement>,
}

/// Captures a cloned snapshot of `project.setups[setup_idx].fixtures`.
#[must_use]
pub fn snapshot_setup_fixtures(project: &ProjectDocument, setup_idx: usize) -> Vec<FixtureBody> {
    project
        .setups
        .get(setup_idx)
        .map(|s| s.fixtures.clone())
        .unwrap_or_default()
}

/// Captures a cloned snapshot of `project.setups[setup_idx].part_placements`.
#[must_use]
pub fn snapshot_setup_placements(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Vec<SetupPartPlacement> {
    project
        .setups
        .get(setup_idx)
        .map(|s| s.part_placements.clone())
        .unwrap_or_default()
}

/// Cross-driver Phase 56 D4/D5 command request dispatched through
/// [`crate::driver::BddDriver::workholding_placement_command_execute`].
#[derive(Debug, Clone)]
pub enum WorkholdingPlacementCommandRequest {
    // D4 — Workholding Fixtures
    AddRotaryChuckFixture {
        setup_idx: usize,
        chuck_diameter_mm: f64,
        chuck_length_mm: f64,
    },
    AddCustomModelFixture {
        setup_idx: usize,
        model_id: String,
        fixture_file_name: String,
    },
    RemoveFixture {
        setup_idx: usize,
        fixture_idx: usize,
    },
    DuplicateFixture {
        setup_idx: usize,
        fixture_idx: usize,
    },
    ReorderFixture {
        setup_idx: usize,
        from_idx: usize,
        to_slot: usize,
    },
    SubmitInvalidFixtureFault {
        setup_idx: usize,
        fault: WorkholdingFixtureFault,
    },

    // D4 — Fixture Plate Hardware & Workholding Wizards
    AddPlateClamp {
        setup_idx: usize,
        fixture_idx: usize,
        bolt_diameter_mm: f64,
        strap_height_mm: f64,
    },
    MovePlateLocatingPin {
        setup_idx: usize,
        fixture_idx: usize,
        pin_idx: usize,
        col: i32,
        row: i32,
    },
    RemovePlateHardware {
        setup_idx: usize,
        fixture_idx: usize,
        hardware_id: String,
    },
    RunWorkholdingWizard {
        setup_idx: usize,
        wizard_kind: WorkholdingWizardKind,
    },
    SubmitInvalidPlateHardwareFault {
        setup_idx: usize,
        fixture_idx: usize,
        fault: PlateHardwareFault,
    },

    // D5 — Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting
    SetMirroredPartPlacement {
        setup_idx: usize,
        model_id: String,
        shift_x_mm: f64,
        shift_y_mm: f64,
    },
    SetSetupModelPoseTranslation {
        setup_idx: usize,
        pose_x_mm: f64,
        pose_y_mm: f64,
    },
    ArrangePartsInGrid {
        setup_idx: usize,
        gap_mm: f64,
        max_row_width_mm: f64,
    },
    AlignPartsMinY {
        setup_idx: usize,
    },
    ApplyMirrorXyPattern {
        setup_idx: usize,
        model_id: String,
        mirror_gap_mm: f64,
    },
    ClearPatternsAndSheetNest {
        setup_idx: usize,
    },
    NestSheetCopies {
        setup_idx: usize,
        model_id: String,
        copy_count: u32,
        gap_mm: f64,
        sheet_width_mm: f64,
        sheet_height_mm: f64,
    },
    SubmitInvalidPlacementFault {
        setup_idx: usize,
        model_id: String,
        fault: PlacementFault,
    },

    // Interactive Undo
    Undo,
}

/// Structured outcome returned by [`crate::driver::BddDriver::workholding_placement_command_execute`].
#[derive(Debug, Clone)]
pub enum WorkholdingPlacementCommandOutcome {
    Done,
    FixtureDuplicated {
        new_idx: usize,
        new_fixture_id: String,
    },
    WizardApplied {
        created_op_ids: Vec<String>,
    },
    MirroredPartPlaced {
        posed_aabb_min_mm: Option<[f64; 3]>,
        posed_aabb_max_mm: Option<[f64; 3]>,
    },
    FixtureFault(P56FixtureFaultObs),
    PlateFault(P56PlateFaultObs),
    PlacementFault(P56PlacementFaultObs),
    Undone {
        label: Option<String>,
    },
}

/// Pure-data per-scenario state recorded by Phase 56 command parity steps (captured cleanly by
/// [`crate::prefix_cache::PrefixSnapshot`]).
#[derive(Debug, Clone, Default)]
pub struct WorkholdingPlacementCommandsState {
    pub has_pending_undo: bool,
    pub removed_fixture_id: Option<String>,
    pub shared_keepout_id: Option<String>,
    pub original_first_fixture_id: Option<String>,
    pub original_second_fixture_id: Option<String>,
    pub duplicated_fixture_id: Option<String>,
    pub fixture_model_id: Option<String>,
    pub fixture_model_file_name: Option<String>,
    pub plate_fixture_idx: Option<usize>,
    pub plate_fixture_id: Option<String>,
    pub locating_pin_id: Option<String>,
    pub wizard_created_op_ids: Vec<String>,
    pub last_fixture_fault: Option<P56FixtureFaultObs>,
    pub last_plate_fault: Option<P56PlateFaultObs>,
    pub last_placement_fault: Option<P56PlacementFaultObs>,
    pub mirrored_aabb_min_mm: Option<[f64; 3]>,
    pub mirrored_aabb_max_mm: Option<[f64; 3]>,
    pub sheet_width_mm: Option<f64>,
    pub sheet_height_mm: Option<f64>,
    pub expected_part_size_xy_mm: Option<[f64; 2]>,
}
