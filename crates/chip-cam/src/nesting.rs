//! Serializable specifications for parametric patterned model instancing (`PartPatternSpec`),
//! part selectors (`PartSelector`), grain direction rules (`GrainDirectionRule`), and 2D sheet
//! nesting (`SheetNestSpec`) stored on [`crate::Setup`].

use std::fmt;

use chip_cad::PartKey;
use serde::{Deserialize, Serialize};

use crate::wcs::CamError;

/// Maximum total instances allowed in a single parametric part pattern.
pub const MAX_PATTERN_INSTANCES: u32 = 256;

fn default_true() -> bool {
    true
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn default_full_sweep_deg() -> f64 {
    360.0
}

/// Serializable selector addressing a whole model, a specific STEP solid body, or a specific
/// patterned/mirrored instance (`<model_id>[:<body_index>][#<instance_id>]`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PartSelector {
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
}

impl PartSelector {
    /// Creates a whole-model selector (`body_index: None, instance_id: None`).
    pub fn whole_model(model_id: impl Into<String>) -> Self {
        Self {
            model_id: model_id.into(),
            body_index: None,
            instance_id: None,
        }
    }

    /// Creates a per-body selector (`body_index: Some(idx), instance_id: None`).
    pub fn model_body(model_id: impl Into<String>, body_index: u32) -> Self {
        Self {
            model_id: model_id.into(),
            body_index: Some(body_index),
            instance_id: None,
        }
    }

    /// Attaches an explicit `instance_id` to this selector.
    #[must_use]
    pub fn with_instance(mut self, instance_id: impl Into<String>) -> Self {
        let id = instance_id.into();
        self.instance_id = if id.is_empty() { None } else { Some(id) };
        self
    }

    /// Converts from a [`PartKey`].
    pub fn from_part_key(key: &PartKey) -> Self {
        Self {
            model_id: key.model_id.clone(),
            body_index: key.body_index,
            instance_id: key.instance_id.clone(),
        }
    }

    /// Converts to a [`PartKey`].
    pub fn to_part_key(&self) -> PartKey {
        PartKey {
            model_id: self.model_id.clone(),
            body_index: self.body_index,
            instance_id: self.instance_id.clone(),
        }
    }

    /// Formats this selector as `<model_id>[:<body_index>][#<instance_id>]`.
    pub fn to_selector_string(&self) -> String {
        let mut out = self.model_id.clone();
        if let Some(bi) = self.body_index {
            out.push(':');
            out.push_str(&bi.to_string());
        }
        if let Some(ref inst) = self.instance_id {
            out.push('#');
            out.push_str(inst);
        }
        out
    }

    /// Parses `<model_id>[:<body_index>][#<instance_id>]`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("selector must not be empty".to_string());
        }
        let (base, instance_id) = if let Some((left, inst)) = trimmed.split_once('#') {
            let inst_trimmed = inst.trim();
            if inst_trimmed.is_empty() {
                return Err("missing instance ID after '#'".to_string());
            }
            if inst_trimmed.contains('#') || inst_trimmed.contains(':') {
                return Err(format!("invalid instance ID '{inst_trimmed}'"));
            }
            (left.trim(), Some(inst_trimmed.to_string()))
        } else {
            (trimmed, None)
        };
        if base.is_empty() {
            return Err("missing model ID before '#'".to_string());
        }
        if let Some((mid, body_str)) = base.split_once(':') {
            let mid = mid.trim();
            if mid.is_empty() {
                return Err("missing model ID before ':'".to_string());
            }
            let body_idx: u32 = body_str
                .trim()
                .parse()
                .map_err(|_| format!("invalid body index '{body_str}'"))?;
            Ok(Self {
                model_id: mid.to_string(),
                body_index: Some(body_idx),
                instance_id,
            })
        } else {
            Ok(Self {
                model_id: base.to_string(),
                body_index: None,
                instance_id,
            })
        }
    }
}

impl fmt::Display for PartSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_selector_string())
    }
}

impl From<PartKey> for PartSelector {
    fn from(value: PartKey) -> Self {
        Self {
            model_id: value.model_id,
            body_index: value.body_index,
            instance_id: value.instance_id,
        }
    }
}

impl From<PartSelector> for PartKey {
    fn from(value: PartSelector) -> Self {
        Self {
            model_id: value.model_id,
            body_index: value.body_index,
            instance_id: value.instance_id,
        }
    }
}

/// Symmetry plane for [`PartPatternSpec::Mirror`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MirrorPlane {
    /// Reflect across the YZ plane (`x = offset_mm`), reflecting X (`x' = 2*offset - x`).
    Yz,
    /// Reflect across the XZ plane (`y = offset_mm`), reflecting Y (`y' = 2*offset - y`).
    Xz,
}

impl MirrorPlane {
    /// Canonical lowercase label for CLI/MCP serialization.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Yz => "yz",
            Self::Xz => "xz",
        }
    }

    /// Parses common plane names (`yz`, `x`, `across-x`, `xz`, `y`, `across-y`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "yz" | "x" | "mirror-x" | "across-x" => Some(Self::Yz),
            "xz" | "y" | "mirror-y" | "across-y" => Some(Self::Xz),
            _ => None,
        }
    }
}

/// Parametric part pattern definition stored on [`crate::Setup::part_patterns`] and expanded into
/// deterministic derived [`crate::SetupPartPlacement`] entries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum PartPatternSpec {
    /// 2D rectangular grid array (`count_x` columns along `+X`, `count_y` rows along `+Y`).
    #[serde(rename = "rectangular_2d")]
    Rectangular2D {
        pattern_id: String,
        source: PartSelector,
        count_x: u32,
        count_y: u32,
        spacing_x_mm: f64,
        spacing_y_mm: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        alternating_mirror_x: bool,
    },
    /// 2D polar / circular array around `center_xy_mm`.
    #[serde(rename = "polar_2d")]
    Polar2D {
        pattern_id: String,
        source: PartSelector,
        count: u32,
        center_xy_mm: [f64; 2],
        /// Optional orbit radius (`mm`). When `0.0`, orbits the source part at its current
        /// radial distance from `center_xy_mm`.
        #[serde(default)]
        radius_mm: f64,
        #[serde(default)]
        start_angle_deg: f64,
        /// Angular span in degrees (`360.0` = evenly spaced full circle without duplicating 0/360).
        #[serde(default = "default_full_sweep_deg")]
        sweep_deg: f64,
        /// Rotate each derived instance around `+Z` to match its orbital angle.
        #[serde(default = "default_true")]
        rotate_instances: bool,
    },
    /// Mirrored copy across a world symmetry plane (`x = offset_mm` or `y = offset_mm`).
    #[serde(rename = "mirror")]
    Mirror {
        pattern_id: String,
        source: PartSelector,
        plane: MirrorPlane,
        #[serde(default)]
        offset_mm: f64,
        #[serde(default = "default_true")]
        keep_original: bool,
    },
}

impl PartPatternSpec {
    /// Returns this pattern's stable `pattern_id`.
    #[inline]
    pub fn pattern_id(&self) -> &str {
        match self {
            Self::Rectangular2D { pattern_id, .. }
            | Self::Polar2D { pattern_id, .. }
            | Self::Mirror { pattern_id, .. } => pattern_id,
        }
    }

    /// Returns the source [`PartSelector`] targeted by this pattern.
    #[inline]
    pub fn source(&self) -> &PartSelector {
        match self {
            Self::Rectangular2D { source, .. }
            | Self::Polar2D { source, .. }
            | Self::Mirror { source, .. } => source,
        }
    }

    /// Canonical lowercase mode identifier.
    #[inline]
    pub const fn mode_label(&self) -> &'static str {
        match self {
            Self::Rectangular2D { .. } => "rectangular_2d",
            Self::Polar2D { .. } => "polar_2d",
            Self::Mirror { .. } => "mirror",
        }
    }

    /// Validates all counts, spacings, angles, and finite coordinates before expansion.
    pub fn validate(&self) -> Result<(), CamError> {
        if self.pattern_id().trim().is_empty() {
            return Err(CamError::InvalidParameter {
                param: "pattern_id",
                value: 0.0,
                reason: "pattern_id must not be empty",
            });
        }
        if self.source().model_id.trim().is_empty() {
            return Err(CamError::InvalidParameter {
                param: "source.model_id",
                value: 0.0,
                reason: "source model_id must not be empty",
            });
        }
        match *self {
            Self::Rectangular2D {
                count_x,
                count_y,
                spacing_x_mm,
                spacing_y_mm,
                ..
            } => {
                if count_x == 0 {
                    return Err(CamError::InvalidParameter {
                        param: "count_x",
                        value: f64::from(count_x),
                        reason: "must be >= 1",
                    });
                }
                if count_y == 0 {
                    return Err(CamError::InvalidParameter {
                        param: "count_y",
                        value: f64::from(count_y),
                        reason: "must be >= 1",
                    });
                }
                let total = count_x.saturating_mul(count_y);
                if total < 2 {
                    return Err(CamError::InvalidParameter {
                        param: "count_x * count_y",
                        value: f64::from(total),
                        reason: "rectangular pattern must produce at least 2 total instances",
                    });
                }
                if total > MAX_PATTERN_INSTANCES {
                    return Err(CamError::InvalidParameter {
                        param: "count_x * count_y",
                        value: f64::from(total),
                        reason: "exceeds maximum allowed pattern instance count (256)",
                    });
                }
                if !spacing_x_mm.is_finite()
                    || spacing_x_mm < 0.0
                    || (count_x > 1 && spacing_x_mm <= 0.0)
                {
                    return Err(CamError::InvalidParameter {
                        param: "spacing_x_mm",
                        value: spacing_x_mm,
                        reason: "must be finite and strictly positive when count_x > 1 (>= 0 otherwise)",
                    });
                }
                if !spacing_y_mm.is_finite()
                    || spacing_y_mm < 0.0
                    || (count_y > 1 && spacing_y_mm <= 0.0)
                {
                    return Err(CamError::InvalidParameter {
                        param: "spacing_y_mm",
                        value: spacing_y_mm,
                        reason: "must be finite and strictly positive when count_y > 1 (>= 0 otherwise)",
                    });
                }
                Ok(())
            }
            Self::Polar2D {
                count,
                center_xy_mm,
                radius_mm,
                start_angle_deg,
                sweep_deg,
                ..
            } => {
                if count < 2 {
                    return Err(CamError::InvalidParameter {
                        param: "count",
                        value: f64::from(count),
                        reason: "polar pattern count must be >= 2",
                    });
                }
                if count > MAX_PATTERN_INSTANCES {
                    return Err(CamError::InvalidParameter {
                        param: "count",
                        value: f64::from(count),
                        reason: "exceeds maximum allowed pattern instance count (256)",
                    });
                }
                if !center_xy_mm[0].is_finite() || !center_xy_mm[1].is_finite() {
                    return Err(CamError::InvalidParameter {
                        param: "center_xy_mm",
                        value: f64::NAN,
                        reason: "center coordinates must be finite",
                    });
                }
                if !radius_mm.is_finite() || radius_mm < 0.0 {
                    return Err(CamError::InvalidParameter {
                        param: "radius_mm",
                        value: radius_mm,
                        reason: "must be finite and >= 0.0",
                    });
                }
                if !start_angle_deg.is_finite() {
                    return Err(CamError::InvalidParameter {
                        param: "start_angle_deg",
                        value: start_angle_deg,
                        reason: "must be finite",
                    });
                }
                if !sweep_deg.is_finite()
                    || sweep_deg.abs() <= 1e-6
                    || sweep_deg.abs() > 360.0 + 1e-6
                {
                    return Err(CamError::InvalidParameter {
                        param: "sweep_deg",
                        value: sweep_deg,
                        reason: "must be finite, non-zero, and within [-360, 360] degrees",
                    });
                }
                Ok(())
            }
            Self::Mirror { offset_mm, .. } => {
                if !offset_mm.is_finite() {
                    return Err(CamError::InvalidParameter {
                        param: "offset_mm",
                        value: offset_mm,
                        reason: "must be finite",
                    });
                }
                Ok(())
            }
        }
    }
}

/// Allowed part Z-rotation policy during 2D sheet nesting (`p47-m4`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum GrainDirectionRule {
    /// Lock orientation strictly to `0°` (preserve exact grain & direction).
    #[default]
    Locked0,
    /// Allow `0°` and `180°` (parallel to sheet grain).
    GrainParallel0Or180,
    /// Allow `0°`, `90°`, `180°`, and `270°` (isotropic sheet materials).
    Orthogonal90,
    /// Allow arbitrary increments `0, step_deg, 2*step_deg, ... < 360°`.
    FreeAngleStep { step_deg: f64 },
}

impl GrainDirectionRule {
    /// Parses CLI/MCP grain-direction mode strings (`locked`, `parallel`, `orthogonal`, `free`).
    pub fn parse(raw: &str, angle_step_deg: Option<f64>) -> Result<Self, CamError> {
        let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
        let rule = match norm.as_str() {
            "locked" | "locked_0" | "0" | "none" => Self::Locked0,
            "parallel" | "grain_parallel" | "grain_parallel_0_or_180" | "180" | "0_180" => {
                Self::GrainParallel0Or180
            }
            "orthogonal" | "orthogonal_90" | "90" | "ortho" => Self::Orthogonal90,
            "free" | "free_angle_step" | "angle_step" | "step" => Self::FreeAngleStep {
                step_deg: angle_step_deg.unwrap_or(15.0),
            },
            _ => {
                return Err(CamError::InvalidParameter {
                    param: "grain_rule",
                    value: 0.0,
                    reason: "expected locked, parallel, orthogonal, or free",
                });
            }
        };
        rule.validate()?;
        Ok(rule)
    }

    /// Validates grain rule parameters (`step_deg > 0 && step_deg <= 180` for `FreeAngleStep`).
    pub fn validate(&self) -> Result<(), CamError> {
        if let Self::FreeAngleStep { step_deg } = *self
            && (!step_deg.is_finite() || step_deg <= 0.0 || step_deg > 180.0)
        {
            return Err(CamError::InvalidParameter {
                param: "grain_rule.step_deg",
                value: step_deg,
                reason: "must be finite and in (0.0, 180.0] degrees",
            });
        }
        Ok(())
    }

    /// Returns the deterministic ordered candidate Z-rotation angles (degrees) in `[0, 360)`.
    pub fn candidate_angles_deg(&self) -> Vec<f64> {
        match *self {
            Self::Locked0 => vec![0.0],
            Self::GrainParallel0Or180 => vec![0.0, 180.0],
            Self::Orthogonal90 => vec![0.0, 90.0, 180.0, 270.0],
            Self::FreeAngleStep { step_deg } => {
                if !step_deg.is_finite() || step_deg <= 0.0 {
                    return vec![0.0];
                }
                let mut angles = Vec::new();
                let mut a = 0.0_f64;
                while a < 360.0 - 1e-6 && angles.len() < 720 {
                    angles.push(a);
                    a += step_deg;
                }
                if angles.is_empty() {
                    angles.push(0.0);
                }
                angles
            }
        }
    }
}

/// Requested nesting quantity for a single source part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetNestQuantity {
    pub part: PartSelector,
    pub quantity: u32,
}

/// Serializable 2D sheet nesting specification stored optionally on [`crate::Setup::sheet_nest`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetNestSpec {
    pub sheet_width_mm: f64,
    pub sheet_height_mm: f64,
    #[serde(default)]
    pub border_margin_mm: f64,
    #[serde(default)]
    pub part_spacing_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_diameter_mm: Option<f64>,
    #[serde(default)]
    pub grain_rule: GrainDirectionRule,
    #[serde(default, skip_serializing_if = "is_false")]
    pub allow_mirror: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub sync_stock: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quantities: Vec<SheetNestQuantity>,
}

impl SheetNestSpec {
    /// Returns the effective inter-part spacing (`max(part_spacing_mm, tool_diameter_mm)`).
    #[inline]
    pub fn effective_part_spacing_mm(&self) -> f64 {
        match self.tool_diameter_mm {
            Some(td) if td.is_finite() && td > 0.0 => self.part_spacing_mm.max(td),
            _ => self.part_spacing_mm,
        }
    }

    /// Validates sheet dimensions, margins, spacing, tool diameter, and grain rule.
    pub fn validate(&self) -> Result<(), CamError> {
        if !self.sheet_width_mm.is_finite() || self.sheet_width_mm <= 0.0 {
            return Err(CamError::InvalidParameter {
                param: "sheet_width_mm",
                value: self.sheet_width_mm,
                reason: "must be finite and > 0.0",
            });
        }
        if !self.sheet_height_mm.is_finite() || self.sheet_height_mm <= 0.0 {
            return Err(CamError::InvalidParameter {
                param: "sheet_height_mm",
                value: self.sheet_height_mm,
                reason: "must be finite and > 0.0",
            });
        }
        if !self.border_margin_mm.is_finite() || self.border_margin_mm < 0.0 {
            return Err(CamError::InvalidParameter {
                param: "border_margin_mm",
                value: self.border_margin_mm,
                reason: "must be finite and >= 0.0",
            });
        }
        if 2.0 * self.border_margin_mm >= self.sheet_width_mm
            || 2.0 * self.border_margin_mm >= self.sheet_height_mm
        {
            return Err(CamError::InvalidParameter {
                param: "border_margin_mm",
                value: self.border_margin_mm,
                reason: "border margin leaves zero usable interior sheet area",
            });
        }
        if !self.part_spacing_mm.is_finite() || self.part_spacing_mm < 0.0 {
            return Err(CamError::InvalidParameter {
                param: "part_spacing_mm",
                value: self.part_spacing_mm,
                reason: "must be finite and >= 0.0",
            });
        }
        if let Some(td) = self.tool_diameter_mm
            && (!td.is_finite() || td < 0.0)
        {
            return Err(CamError::InvalidParameter {
                param: "tool_diameter_mm",
                value: td,
                reason: "must be finite and >= 0.0",
            });
        }
        if self.effective_part_spacing_mm() <= 0.0 {
            return Err(CamError::InvalidParameter {
                param: "part_spacing_mm",
                value: self.effective_part_spacing_mm(),
                reason: "effective inter-part spacing (max of part_spacing_mm and tool_diameter_mm) must be > 0.0",
            });
        }
        self.grain_rule.validate()?;
        for q in &self.quantities {
            if q.quantity == 0 {
                return Err(CamError::InvalidParameter {
                    param: "quantities.quantity",
                    value: 0.0,
                    reason: "per-part nesting quantity must be >= 1",
                });
            }
        }
        Ok(())
    }
}

/// Single placed part instance produced by 2D true-shape sheet nesting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetNestPlacementRecord {
    pub part_key: String,
    pub source_part: PartSelector,
    pub instance_id: String,
    pub translate_xy_mm: [f64; 2],
    pub rotate_z_deg: f64,
    pub mirror_x: bool,
    pub bounds_min_xy_mm: [f64; 2],
    pub bounds_max_xy_mm: [f64; 2],
    pub area_mm2: f64,
}

/// Unplaced overflow part quantity that did not fit within the fixed sheet boundaries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetNestOverflow {
    pub part: PartSelector,
    pub unplaced_count: u32,
    pub reason: String,
}

/// Adjacent placed-instance pair whose wall-to-wall separation falls within shared holding-tab range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetNestSharedTabPair {
    pub part_a: String,
    pub part_b: String,
    pub gap_mm: f64,
}

/// Structured summary returned by 2D true-shape sheet nesting (`chip-project::nest_setup_sheet`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetNestReport {
    pub setup_id: String,
    pub sheet_width_mm: f64,
    pub sheet_height_mm: f64,
    pub border_margin_mm: f64,
    pub effective_spacing_mm: f64,
    pub requested_count: usize,
    pub placed_count: usize,
    pub placed_instances: Vec<SheetNestPlacementRecord>,
    pub unplaced_overflow: Vec<SheetNestOverflow>,
    pub utilization_pct: f64,
    pub used_bounds_xy_mm: Option<[[f64; 2]; 2]>,
    pub stock_synced: bool,
    pub shared_tab_pairs: Vec<SheetNestSharedTabPair>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn part_selector_parses_and_formats_all_forms() {
        let s1 = PartSelector::parse("model_1").unwrap();
        assert_eq!(s1, PartSelector::whole_model("model_1"));
        assert_eq!(s1.to_selector_string(), "model_1");

        let s2 = PartSelector::parse("model_1:2").unwrap();
        assert_eq!(s2, PartSelector::model_body("model_1", 2));
        assert_eq!(s2.to_selector_string(), "model_1:2");

        let s3 = PartSelector::parse("model_1#pat_1_r0_c1").unwrap();
        assert_eq!(
            s3,
            PartSelector::whole_model("model_1").with_instance("pat_1_r0_c1")
        );
        assert_eq!(s3.to_selector_string(), "model_1#pat_1_r0_c1");

        let s4 = PartSelector::parse("model_1:0#mirror_x").unwrap();
        assert_eq!(
            s4,
            PartSelector::model_body("model_1", 0).with_instance("mirror_x")
        );
        assert_eq!(s4.to_selector_string(), "model_1:0#mirror_x");

        assert!(PartSelector::parse("").is_err());
        assert!(PartSelector::parse("#inst").is_err());
        assert!(PartSelector::parse("m1#").is_err());
        assert!(PartSelector::parse("m1:abc").is_err());
    }

    #[test]
    fn pattern_spec_validation_rejects_invalid_inputs() {
        let bad_count = PartPatternSpec::Rectangular2D {
            pattern_id: "p1".into(),
            source: PartSelector::whole_model("m1"),
            count_x: 0,
            count_y: 2,
            spacing_x_mm: 20.0,
            spacing_y_mm: 20.0,
            alternating_mirror_x: false,
        };
        assert!(bad_count.validate().is_err());

        let bad_neg_spacing = PartPatternSpec::Rectangular2D {
            pattern_id: "p1".into(),
            source: PartSelector::whole_model("m1"),
            count_x: 2,
            count_y: 1,
            spacing_x_mm: -5.0,
            spacing_y_mm: 0.0,
            alternating_mirror_x: false,
        };
        assert!(bad_neg_spacing.validate().is_err());

        let bad_polar_sweep = PartPatternSpec::Polar2D {
            pattern_id: "p2".into(),
            source: PartSelector::whole_model("m1"),
            count: 4,
            center_xy_mm: [0.0, 0.0],
            radius_mm: 40.0,
            start_angle_deg: 0.0,
            sweep_deg: 0.0,
            rotate_instances: true,
        };
        assert!(bad_polar_sweep.validate().is_err());

        let ok_rect = PartPatternSpec::Rectangular2D {
            pattern_id: "p1".into(),
            source: PartSelector::whole_model("m1"),
            count_x: 2,
            count_y: 3,
            spacing_x_mm: 50.0,
            spacing_y_mm: 40.0,
            alternating_mirror_x: false,
        };
        assert!(ok_rect.validate().is_ok());
    }
}
