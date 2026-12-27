//! Relocated D4 workholding fixture, modular fixture-plate hardware, and workholding wizard
//! helper routines (kept temporarily `pub` and re-exported through `mutations.rs` and `lib.rs`
//! while front-end crates migrate in parallel, then locked to `pub(crate)` once adoption finishes).

use chip_cam::{
    Block123Layout, CamError, FixtureBody, FixtureGridHoleKind, FixtureKind, FixturePlateClamp,
    FixturePlatePin, FixturePlatePreset, GeometrySelectionItem, GridCoord, InceptionJawMode,
    Operation, ParallelsSpec, RotaryFixturePreset, Setup, SetupBlock123Spec, VBlockSpec,
    VisePreset, WcsOriginMode, grid_coord_to_xy_mm, hole_kind_at, nearest_grid_coord_of_kind,
};
use chip_math::{DVec2, DVec3};

use crate::{
    document::{ProjectDocument, initial_preset_id_for_material},
    mutations::next_unique_setup_id_with_base,
    wizards::{FixturePlateApplyReport, FixturePlateWorkflowPlan, FlipJigPlan, SoftJawPlan},
};

/// Valid workholding fixture presets insertable into a Setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickFixturePreset {
    ViseJaws,
    VisePreset(VisePreset),
    VBlock,
    ParallelsPair,
    SetupBlock123,
    ToeClamp,
    Spoilboard,
    BoxKeepOut,
    CylinderKeepOut,
    FixturePlate(FixturePlatePreset),
    RotaryModule(RotaryFixturePreset),
}

impl QuickFixturePreset {
    pub const ALL: [Self; 11] = [
        Self::ViseJaws,
        Self::VisePreset(VisePreset::InceptionLowProfile),
        Self::VBlock,
        Self::ParallelsPair,
        Self::SetupBlock123,
        Self::ToeClamp,
        Self::Spoilboard,
        Self::FixturePlate(FixturePlatePreset::SmwMetric20mm),
        Self::RotaryModule(RotaryFixturePreset::CarveraAir4thAxis),
        Self::BoxKeepOut,
        Self::CylinderKeepOut,
    ];

    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::ViseJaws | Self::VisePreset(VisePreset::Generic) => "Vise Jaws",
            Self::VisePreset(VisePreset::InceptionLowProfile) => "Inception Low Profile Vise",
            Self::VBlock => "Precision V-Block",
            Self::ParallelsPair => "Machinist Parallels Pair",
            Self::SetupBlock123 => "1-2-3 Setup Block",
            Self::ToeClamp => "Toe Clamp",
            Self::Spoilboard => "Spoilboard",
            Self::BoxKeepOut => "Box Keep-Out",
            Self::CylinderKeepOut => "Cylinder Keep-Out",
            Self::FixturePlate(FixturePlatePreset::SmwMetric20mm) => "Fixture Plate (SMW 20 mm)",
            Self::FixturePlate(FixturePlatePreset::SmwCarveraAir20mm) => {
                "Fixture Plate (SMW Carvera Air 20 mm)"
            }
            Self::FixturePlate(FixturePlatePreset::SmwImperialHalfInch) => {
                "Fixture Plate (SMW 1/2\")"
            }
            Self::FixturePlate(FixturePlatePreset::SmwImperialOneInch) => "Fixture Plate (SMW 1\")",
            Self::FixturePlate(FixturePlatePreset::SmwMicro10mm) => "Fixture Plate (Micro 10 mm)",
            Self::FixturePlate(FixturePlatePreset::Custom) => "Fixture Plate (Custom)",
            Self::RotaryModule(RotaryFixturePreset::CarveraAir4thAxis) => {
                "Rotary Module (Carvera Air 4th-Axis)"
            }
            Self::RotaryModule(RotaryFixturePreset::MakeraZ14thAxis) => {
                "Rotary Module (Makera Z1 4th-Axis)"
            }
            Self::RotaryModule(RotaryFixturePreset::Custom) => "Rotary Module (Custom)",
        }
    }
}

fn resolve_target_index(len: usize, from_idx: usize, to_slot: usize) -> Option<usize> {
    if from_idx >= len || to_slot > len || to_slot == from_idx || to_slot == from_idx + 1 {
        return None;
    }
    Some(if to_slot > from_idx {
        to_slot - 1
    } else {
        to_slot
    })
}

/// Allocates a collision-free unique fixture ID by scanning all existing fixtures in `setup`.
pub(crate) fn next_unique_fixture_id(setup: &Setup, prefix: &str) -> String {
    let base = if prefix.trim().is_empty() {
        "fixture"
    } else {
        prefix.trim()
    };
    let mut n = 1usize;
    loop {
        let cand = format!("{base}_{n}");
        if !setup.fixtures.iter().any(|f| f.id == cand) {
            return cand;
        }
        n += 1;
    }
}

/// Returns a deterministic kind-specific prefix for auto-generated fixture IDs.
pub(crate) const fn fixture_id_prefix_for_kind(kind: &FixtureKind) -> &'static str {
    match kind {
        FixtureKind::ViseJaws { .. } => "vise",
        FixtureKind::ToeClamp { .. } => "clamp",
        FixtureKind::Spoilboard { .. } => "spoilboard",
        FixtureKind::BoxKeepOut { .. } => "keepout",
        FixtureKind::CylinderKeepOut { .. } => "pin",
        FixtureKind::ImportedModel { .. } => "fixture_model",
        FixtureKind::FixturePlate { .. } => "plate",
        FixtureKind::RotaryModule(_) => "rotary",
        FixtureKind::VBlock(_) => "vblock",
        FixtureKind::ParallelsPair(_) => "parallels",
        FixtureKind::SetupBlock123(_) => "block123",
    }
}

/// Allocates a collision-free unique hardware ID across a fixture plate's `pins` and `clamps`.
pub(crate) fn next_unique_plate_hw_id(
    pins: &[FixturePlatePin],
    clamps: &[FixturePlateClamp],
    prefix: &str,
) -> String {
    let base = if prefix.trim().is_empty() {
        "hw"
    } else {
        prefix.trim()
    };
    let mut n = 1usize;
    loop {
        let cand = format!("{base}_{n}");
        if !pins.iter().any(|p| p.id == cand) && !clamps.iter().any(|c| c.id == cand) {
            return cand;
        }
        n += 1;
    }
}

pub(crate) fn snap_plate_coord_if_needed(
    origin_xy: DVec2,
    pitch_mm: f64,
    pattern: chip_cam::FixtureGridPattern,
    plate_size_xy: DVec2,
    hole_dia_mm: f64,
    coord: GridCoord,
    required: FixtureGridHoleKind,
) -> GridCoord {
    let r = 0.5 * hole_dia_mm.max(0.0);
    let bounds_half = DVec2::new(
        (0.5 * plate_size_xy.x - r).max(0.0),
        (0.5 * plate_size_xy.y - r).max(0.0),
    );
    let local_xy = grid_coord_to_xy_mm(DVec2::ZERO, pitch_mm, pattern, coord);
    let in_bounds =
        local_xy.x.abs() <= bounds_half.x + 1e-6 && local_xy.y.abs() <= bounds_half.y + 1e-6;
    if in_bounds && hole_kind_at(pattern, coord).satisfies(required) {
        return coord;
    }
    let xy = origin_xy + local_xy;
    nearest_grid_coord_of_kind(origin_xy, pitch_mm, pattern, xy, required, bounds_half)
        .unwrap_or(coord)
}

/// Moves `project.setups[setup_idx].fixtures[from_idx]` to insertion slot `to_slot`.
pub(crate) fn move_fixture_to_slot_in_project(
    project: &mut ProjectDocument,
    setup_idx: usize,
    from_idx: usize,
    to_slot: usize,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    let dst_idx = resolve_target_index(setup.fixtures.len(), from_idx, to_slot)?;
    let moved = setup.fixtures.remove(from_idx);
    setup.fixtures.insert(dst_idx, moved);
    Some(dst_idx)
}

/// Adds a default workholding fixture of `preset` into `project.setups[setup_idx]` and marks setup ops Dirty.
#[allow(dead_code)]
pub(crate) fn add_fixture_preset_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    preset: QuickFixturePreset,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    match preset {
        QuickFixturePreset::VisePreset(vise_preset) if vise_preset != VisePreset::Generic => {
            return Some(insert_vise_preset_in_setup(
                setup,
                vise_preset,
                InceptionJawMode::Serrated,
            ));
        }
        QuickFixturePreset::VBlock => {
            return Some(insert_vblock_fixture_in_setup(setup, VBlockSpec::default()));
        }
        QuickFixturePreset::ParallelsPair => {
            return Some(insert_parallels_fixture_in_setup(
                setup,
                ParallelsSpec::default(),
            ));
        }
        QuickFixturePreset::SetupBlock123 => {
            return Some(insert_block123_fixture_in_setup(
                setup,
                SetupBlock123Spec::default(),
            ));
        }
        _ => {}
    }
    let body = match preset {
        QuickFixturePreset::ViseJaws | QuickFixturePreset::VisePreset(_) => {
            let id = next_unique_fixture_id(setup, "vise");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::ViseJaws { .. }))
                .count()
                + 1;
            FixtureBody::default_vise(id, format!("Machinist Vise {n}"))
        }
        QuickFixturePreset::VBlock
        | QuickFixturePreset::ParallelsPair
        | QuickFixturePreset::SetupBlock123 => {
            unreachable!("catalog workholding presets handled above")
        }
        QuickFixturePreset::ToeClamp => {
            let id = next_unique_fixture_id(setup, "clamp");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::ToeClamp { .. }))
                .count()
                + 1;
            let yaw = ((n - 1) % 4) as f64 * 90.0;
            FixtureBody::default_toe_clamp(id, format!("Toe Clamp {n}"), DVec2::new(40.0, 0.0), yaw)
        }
        QuickFixturePreset::Spoilboard => {
            let id = next_unique_fixture_id(setup, "spoilboard");
            FixtureBody::default_spoilboard(id, "MDF Spoilboard")
        }
        QuickFixturePreset::BoxKeepOut => {
            let id = next_unique_fixture_id(setup, "keepout");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::BoxKeepOut { .. }))
                .count()
                + 1;
            FixtureBody::default_box_keepout(
                id,
                format!("Keep-Out Box {n}"),
                DVec3::new(50.0, 0.0, 0.0),
            )
        }
        QuickFixturePreset::CylinderKeepOut => {
            let id = next_unique_fixture_id(setup, "pin");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::CylinderKeepOut { .. }))
                .count()
                + 1;
            FixtureBody::default_cylinder_keepout(
                id,
                format!("Keep-Out Pin {n}"),
                DVec2::new(-30.0, 30.0),
                -15.0,
                10.0,
            )
        }
        QuickFixturePreset::FixturePlate(plate_preset) => {
            let id = next_unique_fixture_id(setup, "plate");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
                .count()
                + 1;
            let name = if n == 1 {
                plate_preset.short_name().to_string()
            } else {
                format!("{} {n}", plate_preset.short_name())
            };
            FixtureBody::default_fixture_plate(id, name, plate_preset)
        }
        QuickFixturePreset::RotaryModule(rotary_preset) => {
            let id = next_unique_fixture_id(setup, "rotary");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::RotaryModule(_)))
                .count()
                + 1;
            let name = if n == 1 {
                rotary_preset.short_name().to_string()
            } else {
                format!("{} {n}", rotary_preset.short_name())
            };
            let mut body = FixtureBody::default_rotary_module(id, name, rotary_preset);
            if let FixtureKind::RotaryModule(rot) = &mut body.kind {
                if setup.rotary.is_enabled() {
                    rot.axis = setup.rotary.axis;
                    rot.chuck_end_positive = setup.rotary.chuck_end_positive;
                    rot.center_offset_wcs = setup.rotary.center_offset_wcs.clone();
                }
                setup.rotary.chuck_diameter = rot.chuck_diameter.clone();
                setup.rotary.chuck_length = rot.chuck_length.clone();
            }
            body
        }
    };
    setup.fixtures.push(body);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    Some(setup.fixtures.len() - 1)
}

/// Inserts a modular [`FixtureKind::FixturePlate`] from `preset` into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
#[allow(dead_code)]
pub(crate) fn add_fixture_plate_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    preset: FixturePlatePreset,
) -> Option<usize> {
    add_fixture_preset_in_setup(project, setup_idx, QuickFixturePreset::FixturePlate(preset))
}

/// Inserts a built-in 4th-axis [`FixtureKind::RotaryModule`] from `preset` into
/// `project.setups[setup_idx]`, auto-syncing axis, chuck end, and centerline offset from
/// `setup.rotary` when enabled, marking setup operations Dirty, and returning the new fixture index.
#[allow(dead_code)]
pub(crate) fn add_rotary_module_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    preset: RotaryFixturePreset,
) -> Option<usize> {
    add_fixture_preset_in_setup(project, setup_idx, QuickFixturePreset::RotaryModule(preset))
}

/// Inserts a [`FixtureKind::ViseJaws`] from `preset` and `jaw_mode` directly into `setup`,
/// allocating a unique ID and display name, marking setup operations Dirty, and returning the new
/// fixture index.
#[allow(dead_code)]
pub(crate) fn insert_vise_preset_in_setup(
    setup: &mut Setup,
    preset: VisePreset,
    jaw_mode: InceptionJawMode,
) -> usize {
    let id = next_unique_fixture_id(setup, "vise");
    let n = setup
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::ViseJaws { .. }))
        .count()
        + 1;
    let name = if n == 1 {
        preset.short_name().to_string()
    } else {
        format!("{} {n}", preset.short_name())
    };
    setup
        .fixtures
        .push(FixtureBody::default_vise_preset(id, name, preset, jaw_mode));
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    setup.fixtures.len() - 1
}

/// Inserts a [`FixtureKind::ViseJaws`] from `preset` and `jaw_mode` into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
#[allow(dead_code)]
pub(crate) fn add_vise_preset_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    preset: VisePreset,
    jaw_mode: InceptionJawMode,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    Some(insert_vise_preset_in_setup(setup, preset, jaw_mode))
}

/// Inserts a configured [`FixtureKind::VBlock`] directly into `setup`, allocating a unique ID and
/// display name, marking setup operations Dirty, and returning the new fixture index.
#[allow(dead_code)]
pub(crate) fn insert_vblock_fixture_in_setup(setup: &mut Setup, spec: VBlockSpec) -> usize {
    let id = next_unique_fixture_id(setup, "vblock");
    let n = setup
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::VBlock(_)))
        .count()
        + 1;
    let name = if n == 1 {
        "Precision V-Block".to_string()
    } else {
        format!("Precision V-Block {n}")
    };
    let mut body = FixtureBody::default_vblock(id, name);
    body.kind = FixtureKind::VBlock(Box::new(spec));
    setup.fixtures.push(body);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    setup.fixtures.len() - 1
}

/// Inserts a configured [`FixtureKind::VBlock`] into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
#[allow(dead_code)]
pub(crate) fn add_vblock_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    spec: VBlockSpec,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    Some(insert_vblock_fixture_in_setup(setup, spec))
}

/// Inserts a configured [`FixtureKind::ParallelsPair`] directly into `setup`, allocating a unique
/// ID and display name, marking setup operations Dirty, and returning the new fixture index.
#[allow(dead_code)]
pub(crate) fn insert_parallels_fixture_in_setup(setup: &mut Setup, spec: ParallelsSpec) -> usize {
    let id = next_unique_fixture_id(setup, "parallels");
    let n = setup
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::ParallelsPair(_)))
        .count()
        + 1;
    let name = if n == 1 {
        spec.preset.short_name().to_string()
    } else {
        format!("{} {n}", spec.preset.short_name())
    };
    let mut body = FixtureBody::default_parallels_pair(id, name, spec.preset);
    body.kind = FixtureKind::ParallelsPair(Box::new(spec));
    setup.fixtures.push(body);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    setup.fixtures.len() - 1
}

/// Inserts a configured [`FixtureKind::ParallelsPair`] into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
#[allow(dead_code)]
pub(crate) fn add_parallels_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    spec: ParallelsSpec,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    Some(insert_parallels_fixture_in_setup(setup, spec))
}

/// Inserts a configured [`FixtureKind::SetupBlock123`] directly into `setup`, allocating a unique
/// ID and display name, marking setup operations Dirty, and returning the new fixture index.
#[allow(dead_code)]
pub(crate) fn insert_block123_fixture_in_setup(
    setup: &mut Setup,
    spec: SetupBlock123Spec,
) -> usize {
    let id = next_unique_fixture_id(setup, "block123");
    let n = setup
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::SetupBlock123(_)))
        .count()
        + 1;
    let base_name = if spec.layout == Block123Layout::RiserPair {
        "1-2-3 Setup Blocks"
    } else {
        "1-2-3 Setup Block"
    };
    let name = if n == 1 {
        base_name.to_string()
    } else {
        format!("{base_name} {n}")
    };
    let mut body = FixtureBody::default_setup_block_123(id, name);
    body.kind = FixtureKind::SetupBlock123(Box::new(spec));
    setup.fixtures.push(body);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    setup.fixtures.len() - 1
}

/// Inserts a configured [`FixtureKind::SetupBlock123`] into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
#[allow(dead_code)]
pub(crate) fn add_block123_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    spec: SetupBlock123Spec,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    Some(insert_block123_fixture_in_setup(setup, spec))
}

/// Adds a grid-snapped [`FixturePlatePin`] to `project.setups[setup_idx].fixtures[fixture_idx]`.
///
/// When `snap_to_nearest_valid` is `true`, snaps `pin.grid` to the nearest in-bounds reamed-dowel
/// (or combined) hole if needed. Enforces single `is_reference_datum` uniqueness per fixture plate
/// and marks setup operations Dirty.
#[allow(dead_code)]
pub(crate) fn add_plate_dowel_pin(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    mut pin: FixturePlatePin,
    snap_to_nearest_valid: bool,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    let fixture = setup.fixtures.get_mut(fixture_idx)?;
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &mut fixture.kind
    else {
        return None;
    };

    if pin.id.trim().is_empty()
        || pins.iter().any(|p| p.id == pin.id)
        || clamps.iter().any(|c| c.id == pin.id)
    {
        pin.id = next_unique_plate_hw_id(pins, clamps, "pin");
    }
    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        pin.grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            dowel_hole_dia.value_mm.max(pin.diameter.value_mm),
            pin.grid,
            FixtureGridHoleKind::ReamedDowel,
        );
    }
    if pin.is_reference_datum {
        for existing in pins.iter_mut() {
            existing.is_reference_datum = false;
        }
    }
    pins.push(pin);
    let new_idx = pins.len() - 1;
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    Some(new_idx)
}

/// Updates an existing [`FixturePlatePin`] at `pin_idx`, optionally snapping its grid coordinate
/// to the nearest valid reamed dowel hole and preserving single `is_reference_datum` uniqueness.
#[allow(dead_code)]
pub(crate) fn update_plate_dowel_pin(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    pin_idx: usize,
    mut updated: FixturePlatePin,
    snap_to_nearest_valid: bool,
) -> bool {
    let Some(setup) = project.setups.get_mut(setup_idx) else {
        return false;
    };
    let Some(fixture) = setup.fixtures.get_mut(fixture_idx) else {
        return false;
    };
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        dowel_hole_dia,
        pins,
        ..
    } = &mut fixture.kind
    else {
        return false;
    };
    if pin_idx >= pins.len() {
        return false;
    }

    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        updated.grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            dowel_hole_dia.value_mm.max(updated.diameter.value_mm),
            updated.grid,
            FixtureGridHoleKind::ReamedDowel,
        );
    }
    if updated.is_reference_datum {
        for (i, existing) in pins.iter_mut().enumerate() {
            if i != pin_idx {
                existing.is_reference_datum = false;
            }
        }
    }
    pins[pin_idx] = updated;
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    true
}

/// Adds a grid-snapped [`FixturePlateClamp`] to `project.setups[setup_idx].fixtures[fixture_idx]`.
///
/// When `snap_to_nearest_valid` is `true`, snaps `clamp.bolt_grid` to the nearest in-bounds
/// threaded (or combined) hole if needed, and marks setup operations Dirty.
#[allow(dead_code)]
pub(crate) fn add_plate_clamp(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    mut clamp: FixturePlateClamp,
    snap_to_nearest_valid: bool,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    let fixture = setup.fixtures.get_mut(fixture_idx)?;
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        pins,
        clamps,
        ..
    } = &mut fixture.kind
    else {
        return None;
    };

    if clamp.id.trim().is_empty()
        || pins.iter().any(|p| p.id == clamp.id)
        || clamps.iter().any(|c| c.id == clamp.id)
    {
        clamp.id = next_unique_plate_hw_id(pins, clamps, "clamp");
    }
    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        clamp.bolt_grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            threaded_hole_dia.value_mm,
            clamp.bolt_grid,
            FixtureGridHoleKind::Threaded,
        );
    }
    clamps.push(clamp);
    let new_idx = clamps.len() - 1;
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    Some(new_idx)
}

/// Updates an existing [`FixturePlateClamp`] at `clamp_idx`, optionally snapping `bolt_grid` to the
/// nearest valid threaded hole, and marks setup operations Dirty.
#[allow(dead_code)]
pub(crate) fn update_plate_clamp(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    clamp_idx: usize,
    mut updated: FixturePlateClamp,
    snap_to_nearest_valid: bool,
) -> bool {
    let Some(setup) = project.setups.get_mut(setup_idx) else {
        return false;
    };
    let Some(fixture) = setup.fixtures.get_mut(fixture_idx) else {
        return false;
    };
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        clamps,
        ..
    } = &mut fixture.kind
    else {
        return false;
    };
    if clamp_idx >= clamps.len() {
        return false;
    }

    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        updated.bolt_grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            threaded_hole_dia.value_mm,
            updated.bolt_grid,
            FixtureGridHoleKind::Threaded,
        );
    }
    clamps[clamp_idx] = updated;
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    true
}

/// Removes a dowel pin or bolt-down clamp with `hardware_id` from a modular fixture plate,
/// marking setup operations Dirty when an item was removed.
#[allow(dead_code)]
pub(crate) fn remove_plate_hardware(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    hardware_id: &str,
) -> bool {
    let Some(setup) = project.setups.get_mut(setup_idx) else {
        return false;
    };
    let Some(fixture) = setup.fixtures.get_mut(fixture_idx) else {
        return false;
    };
    let FixtureKind::FixturePlate { pins, clamps, .. } = &mut fixture.kind else {
        return false;
    };

    let before_pins = pins.len();
    let before_clamps = clamps.len();
    pins.retain(|p| p.id != hardware_id);
    clamps.retain(|c| c.id != hardware_id);
    let removed = pins.len() != before_pins || clamps.len() != before_clamps;
    if removed {
        for op in &mut setup.operations {
            op.mark_dirty();
        }
    }
    removed
}

/// Duplicates `project.setups[setup_idx].fixtures[fixture_idx]` directly beneath it and marks ops Dirty.
#[allow(dead_code)]
pub(crate) fn duplicate_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    let mut copy = setup.fixtures.get(fixture_idx)?.clone();
    copy.id = next_unique_fixture_id(setup, "fixture");
    copy.name = format!("{} (Copy)", copy.name);
    copy.offset_for_duplicate();
    let dst = fixture_idx + 1;
    setup.fixtures.insert(dst, copy);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    Some(dst)
}

pub(crate) fn next_unique_sketch_id(project: &ProjectDocument, base: &str) -> String {
    if !project.sketches.iter().any(|s| s.id == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{n}");
        if !project.sketches.iter().any(|s| s.id == cand) {
            return cand;
        }
        n += 1;
    }
}

pub(crate) fn next_unique_shared_avoid_id(project: &ProjectDocument, base: &str) -> String {
    if !project.avoid_regions.iter().any(|r| r.id == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{n}");
        if !project.avoid_regions.iter().any(|r| r.id == cand) {
            return cand;
        }
        n += 1;
    }
}

pub(crate) fn next_unique_op_id_with_base(setup: &Setup, base: &str) -> String {
    if !setup.operations.iter().any(|o| o.id == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{n}");
        if !setup.operations.iter().any(|o| o.id == cand) {
            return cand;
        }
        n += 1;
    }
}

pub(crate) fn remap_sketch_id_in_op(op: &mut Operation, old_id: &str, new_id: &str) {
    if old_id == new_id {
        return;
    }
    for sel in &mut op.selections {
        match sel {
            GeometrySelectionItem::SketchEntity { sketch_id, .. }
            | GeometrySelectionItem::SketchRegion { sketch_id, .. }
            | GeometrySelectionItem::SketchLayerAll { sketch_id, .. }
                if sketch_id == old_id =>
            {
                *sketch_id = new_id.to_string();
            }
            _ => {}
        }
    }
}

pub(crate) fn assign_material_preset_if_missing(project: &ProjectDocument, op: &mut Operation) {
    if op.preset_id.is_some() {
        return;
    }
    let Some(ref tid) = op.tool_id else {
        return;
    };
    let Some(tool) = project.tools.iter().find(|t| &t.id == tid) else {
        return;
    };
    let material = project.effective_workpiece_material();
    op.preset_id = Some(initial_preset_id_for_material(tool, &material));
}

/// Applies a computed [`FlipJigPlan`] to `project` against `project.setups[setup_idx]`, returning
/// the index of the newly appended `setup2_flip`.
pub(crate) fn apply_flip_jig_plan(
    project: &mut ProjectDocument,
    setup_idx: usize,
    mut plan: FlipJigPlan,
) -> Option<usize> {
    if setup_idx >= project.setups.len() {
        return None;
    }
    // Ensure unique pin sketch ID and remap setup1 pin op references
    let old_pin_sk_id = plan.pin_sketch.id.clone();
    let new_pin_sk_id = next_unique_sketch_id(project, &old_pin_sk_id);
    plan.pin_sketch.id = new_pin_sk_id.clone();
    remap_sketch_id_in_op(&mut plan.setup1_pin_op, &old_pin_sk_id, &new_pin_sk_id);
    plan.setup1_pin_op.id =
        next_unique_op_id_with_base(&project.setups[setup_idx], &plan.setup1_pin_op.id);
    assign_material_preset_if_missing(project, &mut plan.setup1_pin_op);

    // Ensure unique setup2 ID
    let new_s2_id = next_unique_setup_id_with_base(project, &plan.setup2_flip.id);
    plan.setup2_flip.id = new_s2_id.clone();
    for op in &mut plan.setup2_flip.operations {
        assign_material_preset_if_missing(project, op);
        op.mark_dirty();
    }

    // Ensure unique spoilboard setup & sketch IDs if present
    if let Some(ref mut sb_setup) = plan.spoilboard_setup {
        let base = sb_setup.id.clone();
        let new_sb_id = if !project.setups.iter().any(|s| s.id == base) && base != new_s2_id {
            base
        } else {
            let mut n = 2usize;
            loop {
                let cand = format!("{base}_{n}");
                if !project.setups.iter().any(|s| s.id == cand) && cand != new_s2_id {
                    break cand;
                }
                n += 1;
            }
        };
        sb_setup.id = new_sb_id.clone();
        if let Some(ref mut sb_sk) = plan.spoilboard_sketch {
            let old_sb_sk_id = sb_sk.id.clone();
            let new_sb_sk_id = if !project.sketches.iter().any(|s| s.id == old_sb_sk_id)
                && old_sb_sk_id != new_pin_sk_id
            {
                old_sb_sk_id.clone()
            } else {
                let mut n = 2usize;
                loop {
                    let cand = format!("{old_sb_sk_id}_{n}");
                    if !project.sketches.iter().any(|s| s.id == cand) && cand != new_pin_sk_id {
                        break cand;
                    }
                    n += 1;
                }
            };
            sb_sk.id = new_sb_sk_id.clone();
            sb_sk.anchor.set_setup_id(new_sb_id);
            for op in &mut sb_setup.operations {
                remap_sketch_id_in_op(op, &old_sb_sk_id, &new_sb_sk_id);
            }
        }
        for op in &mut sb_setup.operations {
            assign_material_preset_if_missing(project, op);
            op.mark_dirty();
        }
    }

    if let Some(new_stock) = plan.updated_setup1_stock {
        project.setups[setup_idx].stock = new_stock;
    }
    project.sketches.push(plan.pin_sketch);
    project.setups[setup_idx]
        .operations
        .insert(0, plan.setup1_pin_op);
    for op in &mut project.setups[setup_idx].operations {
        op.mark_dirty();
    }
    let new_setup_idx = project.setups.len();
    project.setups.push(plan.setup2_flip);
    if let Some(sb_sk) = plan.spoilboard_sketch {
        project.sketches.push(sb_sk);
    }
    if let Some(sb_setup) = plan.spoilboard_setup {
        project.setups.push(sb_setup);
    }
    Some(new_setup_idx)
}

/// Applies a computed [`SoftJawPlan`]'s machining setup and pocket sketch to `project`, returning
/// the index of the newly appended soft-jaw Setup when present.
pub(crate) fn apply_soft_jaw_plan(
    project: &mut ProjectDocument,
    mut plan: SoftJawPlan,
) -> Option<usize> {
    let mut sj_setup = plan.machining_setup.take()?;
    let new_setup_id = next_unique_setup_id_with_base(project, &sj_setup.id);
    sj_setup.id = new_setup_id.clone();
    if let Some(mut sk) = plan.pocket_sketch.take() {
        let old_sk_id = sk.id.clone();
        let new_sk_id = next_unique_sketch_id(project, &old_sk_id);
        sk.id = new_sk_id.clone();
        sk.anchor.set_setup_id(new_setup_id);
        for op in &mut sj_setup.operations {
            remap_sketch_id_in_op(op, &old_sk_id, &new_sk_id);
        }
        project.sketches.push(sk);
    }
    for op in &mut sj_setup.operations {
        assign_material_preset_if_missing(project, op);
        op.mark_dirty();
    }
    let new_setup_idx = project.setups.len();
    project.setups.push(sj_setup);
    Some(new_setup_idx)
}

/// Atomically applies a computed [`FixturePlateWorkflowPlan`] onto `project` against
/// `project.setups[target_setup_idx]`:
/// - Inserts optional Setup 0 (`vise_prep_setup`) immediately before Setup 1 and wires
///   `Setup 0 -> Setup 1 -> Setup 2` volumetric carryover (`carryover_from_setup_id`).
/// - Appends `pin_sketch`, optional `facing_window_sketch`, optional `perimeter_sketch`, and
///   `setup1_shared_avoid`.
/// - Updates Setup 1 stock, fixture plate, WCS override, rapid fixture avoidance, probe macro flag,
///   and generated localized facing / tabbed perimeter operations.
/// - Inserts `setup2_flip_setup` immediately after Setup 1 and marks all affected operations and
///   downstream carryover dependents `Dirty`.
pub(crate) fn apply_fixture_plate_workflow_plan(
    project: &mut ProjectDocument,
    target_setup_idx: usize,
    mut plan: FixturePlateWorkflowPlan,
) -> Result<FixturePlateApplyReport, CamError> {
    if target_setup_idx >= project.setups.len() {
        return Err(CamError::InvalidFixture {
            fixture_name: "Fixture-Plate Dowel Flip Wizard".to_string(),
            reason: format!(
                "target_setup_idx {target_setup_idx} out of range (project has {} setups)",
                project.setups.len()
            ),
        });
    }

    let setup1_id = project.setups[target_setup_idx].id.clone();

    // 1. Ensure unique shared avoid region ID & remap links in extra ops if needed
    let old_avoid_id = plan.setup1_shared_avoid.id.clone();
    let new_avoid_id = next_unique_shared_avoid_id(project, &old_avoid_id);
    plan.setup1_shared_avoid.id = new_avoid_id.clone();
    if old_avoid_id != new_avoid_id {
        for op in &mut plan.setup1_extra_ops {
            for sid in &mut op.avoid.shared_region_ids {
                if sid == &old_avoid_id {
                    *sid = new_avoid_id.clone();
                }
            }
        }
    }

    // 2. Ensure unique Setup 1 fixture plate ID & remap WCS + shared avoid references if needed
    let old_plate1_id = plan.setup1_plate_fixture.id.clone();
    let new_plate1_id = if project.setups[target_setup_idx]
        .fixtures
        .iter()
        .any(|f| f.id == old_plate1_id)
    {
        next_unique_fixture_id(&project.setups[target_setup_idx], &old_plate1_id)
    } else {
        old_plate1_id.clone()
    };
    plan.setup1_plate_fixture.id = new_plate1_id.clone();
    if old_plate1_id != new_plate1_id {
        for fid in &mut plan.setup1_shared_avoid.fixture_ids {
            if fid == &old_plate1_id {
                *fid = new_plate1_id.clone();
            }
        }
        if let WcsOriginMode::FixtureDatumPin { fixture_id, .. } =
            &mut plan.setup1_wcs_override.origin
            && fixture_id == &old_plate1_id
        {
            *fixture_id = new_plate1_id.clone();
        }
    }

    // 3. Ensure unique Setup 0 ID (when present) and wire `pin_sketch`
    let mut vise_prep_setup = plan.vise_prep_setup.take();
    if let Some(ref mut vise) = vise_prep_setup {
        let old_vise_id = vise.id.clone();
        let new_vise_id = next_unique_setup_id_with_base(project, &old_vise_id);
        if new_vise_id != old_vise_id {
            vise.id = new_vise_id.clone();
            plan.pin_sketch.anchor.set_setup_id(new_vise_id);
        }
    }

    let old_pin_sk_id = plan.pin_sketch.id.clone();
    let new_pin_sk_id = next_unique_sketch_id(project, &old_pin_sk_id);
    plan.pin_sketch.id = new_pin_sk_id.clone();
    if let Some(ref mut vise) = vise_prep_setup {
        for op in &mut vise.operations {
            remap_sketch_id_in_op(op, &old_pin_sk_id, &new_pin_sk_id);
            assign_material_preset_if_missing(project, op);
            op.mark_dirty();
        }
    }

    // 4. Ensure unique Setup 1 sketch IDs and remap op selections
    let facing_window_sketch_id = if let Some(ref mut fsk) = plan.facing_window_sketch {
        let old_id = fsk.id.clone();
        let new_id = next_unique_sketch_id(project, &old_id);
        fsk.id = new_id.clone();
        for op in &mut plan.setup1_extra_ops {
            remap_sketch_id_in_op(op, &old_id, &new_id);
        }
        Some(new_id)
    } else {
        None
    };

    let perimeter_sketch_id = if let Some(ref mut psk) = plan.perimeter_sketch {
        let old_id = psk.id.clone();
        let new_id = next_unique_sketch_id(project, &old_id);
        psk.id = new_id.clone();
        for op in &mut plan.setup1_extra_ops {
            remap_sketch_id_in_op(op, &old_id, &new_id);
        }
        Some(new_id)
    } else {
        None
    };

    // 5. Ensure unique Setup 2 ID and match presets on Setup 2 ops
    let mut setup2 = plan.setup2_flip_setup;
    let new_setup2_id = {
        let base = setup2.id.clone();
        let reserved_vise = vise_prep_setup.as_ref().map(|v| v.id.as_str());
        if !project.setups.iter().any(|s| s.id == base) && reserved_vise != Some(base.as_str()) {
            base
        } else {
            let mut n = 2usize;
            loop {
                let cand = format!("{base}_{n}");
                if !project.setups.iter().any(|s| s.id == cand)
                    && reserved_vise != Some(cand.as_str())
                {
                    break cand;
                }
                n += 1;
            }
        }
    };
    setup2.id = new_setup2_id;
    setup2.carryover_from_setup_id = Some(setup1_id.clone());
    for op in &mut setup2.operations {
        assign_material_preset_if_missing(project, op);
        op.mark_dirty();
    }

    // 6. Assign presets on Setup 1 extra ops before taking mutable borrow on setup1
    for op in &mut plan.setup1_extra_ops {
        assign_material_preset_if_missing(project, op);
        op.mark_dirty();
    }

    // 7. Update Setup 1 in place
    let mut setup1_extra_op_ids = Vec::with_capacity(plan.setup1_extra_ops.len());
    {
        let setup1 = &mut project.setups[target_setup_idx];
        if let Some(expanded) = plan.expanded_stock {
            setup1.stock = expanded;
        }
        setup1.fixtures.push(plan.setup1_plate_fixture);
        setup1.wcs = plan.setup1_wcs_override;
        setup1.auto_avoid_fixtures_on_rapids = true;
        setup1.emit_probe_datum_macro = plan.setup1_emit_probe_datum_macro;
        if let Some(ref vise) = vise_prep_setup {
            setup1.carryover_from_setup_id = Some(vise.id.clone());
        }
        for mut op in plan.setup1_extra_ops {
            let unique_id = next_unique_op_id_with_base(setup1, &op.id);
            op.id = unique_id.clone();
            op.mark_dirty();
            setup1_extra_op_ids.push(unique_id);
            setup1.operations.push(op);
        }
        for op in &mut setup1.operations {
            op.mark_dirty();
        }
    }

    // 8. Push sketches & shared avoid region
    project.sketches.push(plan.pin_sketch);
    if let Some(fsk) = plan.facing_window_sketch {
        project.sketches.push(fsk);
    }
    if let Some(psk) = plan.perimeter_sketch {
        project.sketches.push(psk);
    }
    project.avoid_regions.push(plan.setup1_shared_avoid);

    // 9. Insert Setup 0 (before Setup 1) and Setup 2 (after Setup 1)
    let (vise_prep_setup_idx, setup1_idx) = if let Some(vise) = vise_prep_setup {
        project.setups.insert(target_setup_idx, vise);
        (Some(target_setup_idx), target_setup_idx + 1)
    } else {
        (None, target_setup_idx)
    };
    let setup2_idx = setup1_idx + 1;
    project.setups.insert(setup2_idx, setup2);

    // 10. Dirty any downstream setups carrying over from Setup 1
    for setup in project.setups.iter_mut().skip(setup2_idx + 1) {
        if setup.carryover_from_setup_id.is_some() {
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }
    }

    Ok(FixturePlateApplyReport {
        vise_prep_setup_idx,
        setup1_idx,
        setup2_idx,
        pin_sketch_id: new_pin_sk_id,
        facing_window_sketch_id,
        perimeter_sketch_id,
        shared_avoid_id: new_avoid_id,
        setup1_plate_fixture_id: new_plate1_id,
        setup1_extra_op_ids,
        warnings: plan.warnings,
    })
}
