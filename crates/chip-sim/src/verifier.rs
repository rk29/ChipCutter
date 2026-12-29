use chip_math::DVec3;
use serde::{Deserialize, Serialize};

/// Severity level of a simulation diagnostic (`06-simulation.md` §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimSeverity {
    /// Blocks `chipcutter build` and GUI G-code export unless explicitly overridden.
    CriticalError,
    /// Non-blocking machining advisory (shank rub or aggressive vertical plunge).
    Warning,
}

impl SimSeverity {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::CriticalError => "[!]",
            Self::Warning => "[WARN]",
        }
    }
}

/// Specific safety rule triggered during simulation verification (`06-simulation.md` §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimIssueKind {
    /// `G0` rapid move removes stock deeper than rapid tolerance.
    RapidIntoStock,
    /// Cutting or rapid move penetrates below the target STEP B-Rep upper surface (`> gouge_tol`).
    TargetModelGouge,
    /// Engagement depth exceeds `tool.flute_length_mm` (non-cutting shank rub).
    FluteLengthExceeded,
    /// Uncut stock protrudes above `z_tip + tool.stickout_length_mm` within holder/collet radius.
    HolderCollision,
    /// Vertical plunge (`ΔXY == 0`) into material with non-center-cutting tool or excessive depth.
    UnsafeVerticalPlunge,
    /// Full cutter assembly (flute, shank, or collet/holder) collided with an enabled 3D fixture.
    FixtureCollision,
    /// Polar cylindrical heightmap cannot model under-axis voids on eccentric/off-axis rotary parts.
    PolarRotaryCenterlineVoid,
    /// Top-down 2.5D heightmap cannot model overhanging roofs or 3D undercuts.
    HeightmapUndercutAdvisory,
}

impl SimIssueKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::RapidIntoStock => "Rapid-into-Stock Crash",
            Self::TargetModelGouge => "Target Model Gouge",
            Self::FluteLengthExceeded => "Flute Length Exceeded (Shank Rub)",
            Self::HolderCollision => "Holder / Collet Collision",
            Self::UnsafeVerticalPlunge => "Excessive Vertical Plunge",
            Self::FixtureCollision => "Fixture / Clamp Collision",
            Self::PolarRotaryCenterlineVoid => "Off-Axis Rotary Geometry (Polar Limitation)",
            Self::HeightmapUndercutAdvisory => "Undercut Feature (Heightmap Limitation)",
        }
    }

    pub const fn default_severity(self) -> SimSeverity {
        match self {
            Self::RapidIntoStock
            | Self::TargetModelGouge
            | Self::HolderCollision
            | Self::FixtureCollision => SimSeverity::CriticalError,
            Self::FluteLengthExceeded
            | Self::UnsafeVerticalPlunge
            | Self::PolarRotaryCenterlineVoid
            | Self::HeightmapUndercutAdvisory => SimSeverity::Warning,
        }
    }
}

/// Structured simulation diagnostic clickable in the UI to jump the camera + timeline scrubber
/// straight to the offending motion span (`06-simulation.md` §4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimDiagnostic {
    pub severity: SimSeverity,
    pub kind: SimIssueKind,
    pub op_idx: usize,
    pub op_id: String,
    pub op_name: String,
    pub tool_number: u32,
    pub global_seg_idx: usize,
    pub timeline_time_sec: f64,
    pub location_wcs: DVec3,
    /// Worst violation magnitude in millimeters (crash depth, gouge depth, shank rub, or plunge excess).
    pub max_excess_mm: f64,
    pub message: String,
    /// Offending workholding fixture ID when `kind == SimIssueKind::FixtureCollision`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixture_id: Option<String>,
    /// Human-readable workholding fixture name when `kind == SimIssueKind::FixtureCollision`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixture_name: Option<String>,
    /// Human-readable owning part or STEP body name when `kind == SimIssueKind::TargetModelGouge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_name: Option<String>,
    /// 1-based G-code source line number when simulating standalone G-code (`chip-gcode`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_line: Option<usize>,
    /// Trimmed offending G-code block text when simulating standalone G-code (`chip-gcode`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_gcode: Option<String>,
}

impl SimDiagnostic {
    /// Builds a non-critical advisory warning explaining that polar cylindrical heightmap
    /// simulation cannot model under-axis voids on eccentric/off-axis rotary parts and
    /// recommending **Tri-Dexel (3D Volumetric)** simulation instead.
    pub fn polar_rotary_centerline_void(location_wcs: DVec3) -> Self {
        Self {
            severity: SimIssueKind::PolarRotaryCenterlineVoid.default_severity(),
            kind: SimIssueKind::PolarRotaryCenterlineVoid,
            op_idx: 0,
            op_id: String::new(),
            op_name: "Setup Simulation".to_string(),
            tool_number: 0,
            global_seg_idx: 0,
            timeline_time_sec: 0.0,
            location_wcs,
            max_excess_mm: 0.0,
            message: "Target rotary part has off-axis geometry leaving the rotary centerline open; polar cylindrical heightmap simulation cannot model under-axis voids or inner clearance gaps. Switch to Tri-Dexel (3D Volumetric) simulation for accurate volumetric stock and metrology.".to_string(),
            fixture_id: None,
            fixture_name: None,
            part_name: None,
            source_line: None,
            source_gcode: None,
        }
    }

    /// Builds a non-critical advisory warning explaining that 2.5D top-down heightmap simulation
    /// cannot model overhanging roofs or undercut features and recommending **Tri-Dexel (3D
    /// Volumetric)** stock simulation instead.
    pub fn heightmap_undercut_advisory(location_wcs: DVec3) -> Self {
        Self {
            severity: SimIssueKind::HeightmapUndercutAdvisory.default_severity(),
            kind: SimIssueKind::HeightmapUndercutAdvisory,
            op_idx: 0,
            op_id: String::new(),
            op_name: "Setup Simulation".to_string(),
            tool_number: 0,
            global_seg_idx: 0,
            timeline_time_sec: 0.0,
            location_wcs,
            max_excess_mm: 0.0,
            message: "Undercut feature or relieved-neck undercut cutter active: 2.5D top-down heightmap simulation cannot model overhanging roofs or 3D undercuts. Switch to Tri-Dexel (3D Volumetric) simulation for accurate stock removal and collision checks.".to_string(),
            fixture_id: None,
            fixture_name: None,
            part_name: None,
            source_line: None,
            source_gcode: None,
        }
    }
}

/// Single-pass canonical tally of simulation diagnostics by severity and [`SimIssueKind`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimDiagnosticCounts {
    pub total: usize,
    pub critical_errors: usize,
    pub warnings: usize,
    pub rapid_into_stock: usize,
    pub target_model_gouge: usize,
    pub flute_length_exceeded: usize,
    pub holder_collision: usize,
    pub unsafe_vertical_plunge: usize,
    pub fixture_collision: usize,
    pub polar_rotary_centerline_void: usize,
    #[serde(default)]
    pub heightmap_undercut_advisory: usize,
}

impl SimDiagnosticCounts {
    /// Tallies every diagnostic in a single pass.
    ///
    /// Severity counts (`critical_errors`, `warnings`) are derived strictly from `d.severity`
    /// so runtime escalations (e.g., `FluteLengthExceeded` or `UnsafeVerticalPlunge` elevated
    /// to `CriticalError`) are preserved accurately.
    #[must_use]
    pub fn from_diagnostics(diagnostics: &[SimDiagnostic]) -> Self {
        let mut counts = Self::default();
        for d in diagnostics {
            counts.total += 1;
            match d.severity {
                SimSeverity::CriticalError => counts.critical_errors += 1,
                SimSeverity::Warning => counts.warnings += 1,
            }
            match d.kind {
                SimIssueKind::RapidIntoStock => counts.rapid_into_stock += 1,
                SimIssueKind::TargetModelGouge => counts.target_model_gouge += 1,
                SimIssueKind::FluteLengthExceeded => counts.flute_length_exceeded += 1,
                SimIssueKind::HolderCollision => counts.holder_collision += 1,
                SimIssueKind::UnsafeVerticalPlunge => counts.unsafe_vertical_plunge += 1,
                SimIssueKind::FixtureCollision => counts.fixture_collision += 1,
                SimIssueKind::PolarRotaryCenterlineVoid => counts.polar_rotary_centerline_void += 1,
                SimIssueKind::HeightmapUndercutAdvisory => counts.heightmap_undercut_advisory += 1,
            }
        }
        counts
    }

    /// Returns `true` when zero critical errors were reported (warnings alone do not fail `passed`).
    #[must_use]
    pub const fn passed(&self) -> bool {
        self.critical_errors == 0
    }

    /// Returns `true` when at least one critical error was reported.
    #[must_use]
    pub const fn has_critical_errors(&self) -> bool {
        self.critical_errors > 0
    }

    /// Returns `true` when at least one warning was reported.
    #[must_use]
    pub const fn has_warnings(&self) -> bool {
        self.warnings > 0
    }

    /// Returns the number of diagnostics recorded for a specific [`SimIssueKind`].
    #[must_use]
    pub const fn count_of(&self, kind: SimIssueKind) -> usize {
        match kind {
            SimIssueKind::RapidIntoStock => self.rapid_into_stock,
            SimIssueKind::TargetModelGouge => self.target_model_gouge,
            SimIssueKind::FluteLengthExceeded => self.flute_length_exceeded,
            SimIssueKind::HolderCollision => self.holder_collision,
            SimIssueKind::UnsafeVerticalPlunge => self.unsafe_vertical_plunge,
            SimIssueKind::FixtureCollision => self.fixture_collision,
            SimIssueKind::PolarRotaryCenterlineVoid => self.polar_rotary_centerline_void,
            SimIssueKind::HeightmapUndercutAdvisory => self.heightmap_undercut_advisory,
        }
    }

    /// Returns `true` when at least one diagnostic of `kind` was recorded.
    #[must_use]
    pub const fn has_kind(&self, kind: SimIssueKind) -> bool {
        self.count_of(kind) > 0
    }

    /// Returns `true` when at least one diagnostic matching any entry in `kinds` was recorded.
    #[must_use]
    pub fn has_any_kind(&self, kinds: &[SimIssueKind]) -> bool {
        kinds.iter().any(|&k| self.has_kind(k))
    }

    /// Accumulates `other` into `self`.
    pub const fn merge(&mut self, other: Self) {
        self.total += other.total;
        self.critical_errors += other.critical_errors;
        self.warnings += other.warnings;
        self.rapid_into_stock += other.rapid_into_stock;
        self.target_model_gouge += other.target_model_gouge;
        self.flute_length_exceeded += other.flute_length_exceeded;
        self.holder_collision += other.holder_collision;
        self.unsafe_vertical_plunge += other.unsafe_vertical_plunge;
        self.fixture_collision += other.fixture_collision;
        self.polar_rotary_centerline_void += other.polar_rotary_centerline_void;
        self.heightmap_undercut_advisory += other.heightmap_undercut_advisory;
    }

    /// Iterates over offending fixture IDs reported by [`SimIssueKind::FixtureCollision`]
    /// diagnostics in diagnostic order.
    pub fn colliding_fixture_id_refs(diagnostics: &[SimDiagnostic]) -> impl Iterator<Item = &str> {
        diagnostics
            .iter()
            .filter(|d| d.kind == SimIssueKind::FixtureCollision)
            .filter_map(|d| d.fixture_id.as_deref())
    }

    /// Returns the deduplicated, deterministically sorted fixture IDs reported by
    /// [`SimIssueKind::FixtureCollision`] diagnostics.
    #[must_use]
    pub fn colliding_fixture_ids(diagnostics: &[SimDiagnostic]) -> Vec<String> {
        let unique: std::collections::BTreeSet<&str> =
            Self::colliding_fixture_id_refs(diagnostics).collect();
        unique.into_iter().map(str::to_string).collect()
    }
}

impl std::ops::AddAssign for SimDiagnosticCounts {
    fn add_assign(&mut self, rhs: Self) {
        self.merge(rhs);
    }
}

impl std::iter::Sum for SimDiagnosticCounts {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        let mut acc = Self::default();
        for item in iter {
            acc.merge(item);
        }
        acc
    }
}

impl<'a> std::iter::Sum<&'a Self> for SimDiagnosticCounts {
    fn sum<I: Iterator<Item = &'a Self>>(iter: I) -> Self {
        let mut acc = Self::default();
        for &item in iter {
            acc.merge(item);
        }
        acc
    }
}

/// Tolerances governing automated crash & gouge detection (`06-simulation.md`).
///
/// Unified with [`chip_stock::StockVerifyTolerances`] so verification thresholds have a single
/// canonical definition across `chip-stock`, `chip-sim`, `chip-project`, and `chip-gui`.
pub type SimVerificationConfig = chip_stock::StockVerifyTolerances;

#[cfg(test)]
mod tests {
    use super::*;

    fn make_diag(
        kind: SimIssueKind,
        severity: SimSeverity,
        fixture_id: Option<&str>,
    ) -> SimDiagnostic {
        SimDiagnostic {
            severity,
            kind,
            op_idx: 0,
            op_id: "op_1".to_string(),
            op_name: "Op 1".to_string(),
            tool_number: 1,
            global_seg_idx: 0,
            timeline_time_sec: 0.0,
            location_wcs: DVec3::ZERO,
            max_excess_mm: 1.0,
            message: format!("{kind:?}"),
            fixture_id: fixture_id.map(str::to_string),
            fixture_name: fixture_id.map(str::to_string),
            part_name: None,
            source_line: None,
            source_gcode: None,
        }
    }

    #[test]
    fn counts_all_kinds_and_preserves_escalated_severities() {
        let diags = vec![
            make_diag(
                SimIssueKind::RapidIntoStock,
                SimSeverity::CriticalError,
                None,
            ),
            make_diag(
                SimIssueKind::TargetModelGouge,
                SimSeverity::CriticalError,
                None,
            ),
            make_diag(
                SimIssueKind::HolderCollision,
                SimSeverity::CriticalError,
                None,
            ),
            make_diag(
                SimIssueKind::FixtureCollision,
                SimSeverity::CriticalError,
                Some("clamp_a"),
            ),
            // Runtime-escalated warnings -> CriticalError!
            make_diag(
                SimIssueKind::FluteLengthExceeded,
                SimSeverity::CriticalError,
                None,
            ),
            make_diag(
                SimIssueKind::UnsafeVerticalPlunge,
                SimSeverity::CriticalError,
                None,
            ),
            // Regular advisory warnings
            make_diag(
                SimIssueKind::FluteLengthExceeded,
                SimSeverity::Warning,
                None,
            ),
            make_diag(
                SimIssueKind::UnsafeVerticalPlunge,
                SimSeverity::Warning,
                None,
            ),
            SimDiagnostic::polar_rotary_centerline_void(DVec3::ZERO),
        ];

        let counts = SimDiagnosticCounts::from_diagnostics(&diags);
        assert_eq!(counts.total, 9);
        assert_eq!(counts.critical_errors, 6);
        assert_eq!(counts.warnings, 3);
        assert_eq!(counts.rapid_into_stock, 1);
        assert_eq!(counts.target_model_gouge, 1);
        assert_eq!(counts.flute_length_exceeded, 2);
        assert_eq!(counts.holder_collision, 1);
        assert_eq!(counts.unsafe_vertical_plunge, 2);
        assert_eq!(counts.fixture_collision, 1);
        assert_eq!(counts.polar_rotary_centerline_void, 1);

        assert!(!counts.passed());
        assert!(counts.has_critical_errors());
        assert!(counts.has_warnings());
        assert_eq!(counts.count_of(SimIssueKind::FluteLengthExceeded), 2);
        assert!(counts.has_kind(SimIssueKind::PolarRotaryCenterlineVoid));
        assert!(
            counts.has_any_kind(&[SimIssueKind::HolderCollision, SimIssueKind::RapidIntoStock,])
        );
    }

    #[test]
    fn passed_merge_add_assign_and_sum_behave_canonically() {
        let warn_only = SimDiagnosticCounts::from_diagnostics(&[
            make_diag(
                SimIssueKind::UnsafeVerticalPlunge,
                SimSeverity::Warning,
                None,
            ),
            SimDiagnostic::polar_rotary_centerline_void(DVec3::ZERO),
        ]);
        assert!(warn_only.passed());
        assert!(!warn_only.has_critical_errors());
        assert!(warn_only.has_warnings());
        assert!(
            !warn_only
                .has_any_kind(&[SimIssueKind::FixtureCollision, SimIssueKind::RapidIntoStock,])
        );

        let crit_only = SimDiagnosticCounts::from_diagnostics(&[make_diag(
            SimIssueKind::FixtureCollision,
            SimSeverity::CriticalError,
            Some("jaw_1"),
        )]);
        assert!(!crit_only.passed());
        assert!(crit_only.has_critical_errors());
        assert!(!crit_only.has_warnings());

        let mut merged = warn_only;
        merged += crit_only;
        let summed: SimDiagnosticCounts = [warn_only, crit_only].into_iter().sum();
        let summed_ref: SimDiagnosticCounts = [warn_only, crit_only].iter().sum();
        assert_eq!(merged, summed);
        assert_eq!(merged, summed_ref);
        assert_eq!(summed.total, 3);
        assert_eq!(summed.critical_errors, 1);
        assert_eq!(summed.warnings, 2);
        assert_eq!(summed.fixture_collision, 1);
        assert_eq!(summed.unsafe_vertical_plunge, 1);
        assert_eq!(summed.polar_rotary_centerline_void, 1);
        assert!(!summed.passed());
    }

    #[test]
    fn colliding_fixture_ids_deduplicates_sorts_and_ignores_non_fixture_diagnostics() {
        let diags = vec![
            make_diag(
                SimIssueKind::FixtureCollision,
                SimSeverity::CriticalError,
                Some("vise_jaw"),
            ),
            make_diag(
                SimIssueKind::RapidIntoStock,
                SimSeverity::CriticalError,
                Some("ignored_non_fixture"),
            ),
            make_diag(
                SimIssueKind::FixtureCollision,
                SimSeverity::CriticalError,
                None,
            ),
            make_diag(
                SimIssueKind::FixtureCollision,
                SimSeverity::CriticalError,
                Some("clamp_a"),
            ),
            make_diag(
                SimIssueKind::FixtureCollision,
                SimSeverity::CriticalError,
                Some("vise_jaw"),
            ),
        ];

        assert_eq!(
            SimDiagnosticCounts::colliding_fixture_ids(&diags),
            vec!["clamp_a".to_string(), "vise_jaw".to_string()]
        );
        let refs: Vec<&str> = SimDiagnosticCounts::colliding_fixture_id_refs(&diags).collect();
        assert_eq!(refs, vec!["vise_jaw", "clamp_a", "vise_jaw"]);
    }
}
