//! Canonical RS274NGC / GRBL / LinuxCNC / Fanuc / Haas modal state machine.

use chip_cl::{ArcPlane, WorkOffsetSlot};
use chip_math::{DVec3, MM_PER_INCH};
use chip_tools::{CoolantMode, SpindleDirection};
use serde::{Deserialize, Serialize};

use crate::cycles::CannedCycleState;

/// Fallback unit system when a G-code file omits an explicit `G20`/`G21` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitsFallback {
    #[default]
    Millimeters,
    Inches,
}

/// Default arc `I`/`J`/`K` center interpretation before an explicit `G90.1`/`G91.1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArcCenterInputMode {
    #[default]
    Incremental,
    Absolute,
}

/// Active coordinate distance mode (`G90` absolute vs `G91` incremental).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum DistanceMode {
    #[default]
    Absolute,
    Incremental,
}

/// Active feedrate interpretation (`G94` units/min vs `G93` inverse-time `1/min`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum FeedMode {
    #[default]
    UnitsPerMin,
    InverseTime,
}

/// Canned cycle retract height policy (`G98` initial Z vs `G99` R-plane).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum RetractMode {
    #[default]
    InitialZ,
    RPlane,
}

/// Active modal Group 1 motion code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MotionMode {
    Rapid,
    Linear,
    ArcCw,
    ArcCcw,
    DrillSimple,    // G81
    DrillDwell,     // G82
    DrillDeepPeck,  // G83
    DrillChipBreak, // G73
}

impl MotionMode {
    #[inline]
    pub(crate) const fn is_canned(self) -> bool {
        matches!(
            self,
            Self::DrillSimple | Self::DrillDwell | Self::DrillDeepPeck | Self::DrillChipBreak
        )
    }
}

/// Mutable controller modal state tracked across blocks during G-code parsing.
#[derive(Debug, Clone)]
pub(crate) struct ModalState {
    pub units_is_inch: bool,
    pub explicit_units_seen: bool,
    pub initial_units: UnitsFallback,
    pub distance_mode: DistanceMode,
    pub arc_ijk_mode: ArcCenterInputMode,
    pub plane: ArcPlane,
    pub motion_mode: Option<MotionMode>,
    pub active_wcs: Option<WorkOffsetSlot>,
    pub feed_mode: FeedMode,
    /// Active linear feedrate in canonical `mm/min`.
    pub feed_mm_min: f64,
    pub spindle_rpm: f64,
    pub spindle_dir: Option<SpindleDirection>,
    pub warned_spindle_off_in_run: bool,
    pub coolant: CoolantMode,
    pub tool_number: u32,
    pub pending_tool_number: Option<u32>,
    pub length_offset_h: Option<u32>,
    pub retract_mode: RetractMode,
    pub canned: CannedCycleState,
    /// Current tool tip position in canonical `f64` Setup WCS millimeters.
    pub cur_pos: DVec3,
    pub has_pos: bool,
    /// Current 4th-axis rotary angle in degrees.
    pub cur_rotary_deg: f64,
    pub rotary_axis_letter: Option<char>,
    /// Highest safe Z observed in the program (used for `G53`/`G28`/`G30` safe retract lifts).
    pub max_safe_z_mm: f64,
}

impl ModalState {
    pub(crate) fn new(units_fallback: UnitsFallback, arc_ijk_mode: ArcCenterInputMode) -> Self {
        let units_is_inch = matches!(units_fallback, UnitsFallback::Inches);
        Self {
            units_is_inch,
            explicit_units_seen: false,
            initial_units: units_fallback,
            distance_mode: DistanceMode::Absolute,
            arc_ijk_mode,
            plane: ArcPlane::XY,
            motion_mode: None,
            active_wcs: None,
            feed_mode: FeedMode::UnitsPerMin,
            feed_mm_min: 0.0,
            spindle_rpm: 0.0,
            spindle_dir: None,
            warned_spindle_off_in_run: false,
            coolant: CoolantMode::Disabled,
            tool_number: 1,
            pending_tool_number: None,
            length_offset_h: None,
            retract_mode: RetractMode::InitialZ,
            canned: CannedCycleState::default(),
            cur_pos: DVec3::ZERO,
            has_pos: false,
            cur_rotary_deg: 0.0,
            rotary_axis_letter: None,
            max_safe_z_mm: 15.0,
        }
    }

    /// Converts a linear coordinate, offset, radius, or `G94` feedrate from active G-code units
    /// (`G20` in / `G21` mm) into canonical `f64` millimeters (or `mm/min`).
    #[inline]
    pub(crate) fn to_mm(&self, value: f64) -> f64 {
        if self.units_is_inch {
            value * MM_PER_INCH
        } else {
            value
        }
    }

    #[inline]
    pub(crate) fn safe_retract_z_mm(&self, header_clearance_z_mm: Option<f64>) -> f64 {
        let mut z = self.max_safe_z_mm;
        if let Some(h_z) = header_clearance_z_mm
            && h_z.is_finite()
        {
            z = z.max(h_z);
        }
        if self.has_pos {
            z = z.max(self.cur_pos.z);
        }
        z
    }

    #[inline]
    pub(crate) fn observe_z_mm(&mut self, z_mm: f64) {
        if z_mm.is_finite() && z_mm > self.max_safe_z_mm {
            self.max_safe_z_mm = z_mm;
        }
    }
}
