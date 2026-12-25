//! Cutter, Taper & Holder Axial Profile Caliper (`chip-tools`, Tool B5).
//!
//! Computes canonical derived cutting-tool dimensions, stepped holder profiles, and arbitrary
//! axial height evaluations `R(dZ)` / `Dia(dZ)` + [`CutterProfileZone`] backed directly by
//! [`ToolAssemblyEnvelope`] and [`AnalyticCutterEnvelope`].

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    envelope::{AnalyticCutterEnvelope, CutterEnvelopeShape, ProfileZone, ToolAssemblyEnvelope},
    model::{CutterGeometry, CutterKind, Tool},
};

/// Errors returned when evaluating a tool axial profile at invalid `dZ` heights.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ToolCaliperError {
    #[error("axial height dZ ({dz_mm:.4} mm) must be >= 0.0 mm")]
    NegativeAxialHeight { dz_mm: f64 },
    #[error("axial height dZ must be finite")]
    NonFiniteAxialHeight,
}

/// Fine-grained axial profile zone along a cutter + holder assembly (`dZ >= 0` above cutter tip).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutterProfileZone {
    Tip,
    Flute,
    Taper,
    Neck,
    Shank,
    Holder,
}

impl CutterProfileZone {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Tip => "tip",
            Self::Flute => "flute",
            Self::Taper => "taper",
            Self::Neck => "neck",
            Self::Shank => "shank",
            Self::Holder => "holder",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Tip => "Tip",
            Self::Flute => "Flute",
            Self::Taper => "Taper",
            Self::Neck => "Neck",
            Self::Shank => "Shank",
            Self::Holder => "Holder",
        }
    }
}

/// Single `(z_mm, radius_mm)` step station along the tool holder / collet profile.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HolderStepEntry {
    pub z_mm: f64,
    pub radius_mm: f64,
    pub diameter_mm: f64,
}

/// Evaluated cutter/holder radius, diameter, and [`CutterProfileZone`] at an axial height `dz_mm`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AxialProfileProbe {
    pub dz_mm: f64,
    pub radius_mm: f64,
    pub diameter_mm: f64,
    pub zone: CutterProfileZone,
}

/// Canonical derived cutter dimensions, holder step table, and evaluated axial probes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolProfileReport {
    pub tool_id: String,
    pub tool_number: u32,
    pub tool_name: String,
    pub cutter_kind: CutterKind,
    pub cutting_diameter_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_diameter_mm: Option<f64>,
    pub upper_diameter_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper_half_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub included_angle_deg: Option<f64>,
    pub flute_length_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neck_diameter_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neck_length_mm: Option<f64>,
    pub shank_diameter_mm: f64,
    pub overall_length_mm: f64,
    pub stickout_length_mm: f64,
    pub effective_non_rubbing_reach_mm: f64,
    pub holder_start_z_mm: f64,
    pub holder_nut_diameter_mm: f64,
    pub holder_body_diameter_mm: f64,
    pub holder_steps: Vec<HolderStepEntry>,
    pub probes: Vec<AxialProfileProbe>,
}

/// Evaluates canonical derived dimensions, holder step table, and `R(dZ)` / `Dia(dZ)` / zone
/// probes for `tool` at every requested axial height `dz_mm` above the cutter tip.
pub fn inspect_tool_profile(
    tool: &Tool,
    probe_dz_mm: &[f64],
) -> Result<ToolProfileReport, ToolCaliperError> {
    for &dz in probe_dz_mm {
        if !dz.is_finite() {
            return Err(ToolCaliperError::NonFiniteAxialHeight);
        }
        if dz < 0.0 {
            return Err(ToolCaliperError::NegativeAxialHeight { dz_mm: dz });
        }
    }

    let asm = ToolAssemblyEnvelope::from_tool(tool);
    let env = asm.envelope;
    let stations = asm.revolved_assembly_profile(24);

    let holder_steps: Vec<HolderStepEntry> = stations
        .iter()
        .filter(|st| st.zone == ProfileZone::Holder && st.r_mm > 1e-6)
        .map(|st| HolderStepEntry {
            z_mm: st.z_mm,
            radius_mm: st.r_mm,
            diameter_mm: 2.0 * st.r_mm,
        })
        .collect();

    let (tip_diameter_mm, corner_radius_mm, taper_half_angle_deg, included_angle_deg) =
        derived_geometry_angles(&tool.geometry);

    let (neck_diameter_mm, neck_length_mm) = if asm.has_relieved_neck() {
        (Some(2.0 * asm.neck_radius_mm()), Some(asm.neck_length_mm()))
    } else {
        (None, None)
    };

    let mut probes = Vec::with_capacity(probe_dz_mm.len());
    for &dz in probe_dz_mm {
        let radius_mm = asm.radius_at_dz(dz).unwrap_or(0.0);
        let zone = classify_axial_zone(&asm, &env, dz);
        probes.push(AxialProfileProbe {
            dz_mm: dz,
            radius_mm,
            diameter_mm: 2.0 * radius_mm,
            zone,
        });
    }

    Ok(ToolProfileReport {
        tool_id: tool.id.0.clone(),
        tool_number: tool.tool_number,
        tool_name: tool.name.clone(),
        cutter_kind: tool.geometry.kind(),
        cutting_diameter_mm: tool.geometry.cutting_diameter_mm(),
        tip_diameter_mm,
        upper_diameter_mm: 2.0 * asm.cutting_radius_mm(),
        corner_radius_mm,
        taper_half_angle_deg,
        included_angle_deg,
        flute_length_mm: asm.flute_length_mm(),
        neck_diameter_mm,
        neck_length_mm,
        shank_diameter_mm: 2.0 * asm.shank_radius_mm(),
        overall_length_mm: asm.overall_length_mm(),
        stickout_length_mm: asm.stickout_length_mm,
        effective_non_rubbing_reach_mm: asm.effective_non_rubbing_reach_mm,
        holder_start_z_mm: asm.holder.stickout_length_mm,
        holder_nut_diameter_mm: 2.0 * asm.holder.nut_radius_mm,
        holder_body_diameter_mm: 2.0 * asm.holder.body_radius_mm,
        holder_steps,
        probes,
    })
}

fn derived_geometry_angles(
    geom: &CutterGeometry,
) -> (Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
    match *geom {
        CutterGeometry::FlatEndmill { diameter_mm, .. } => (Some(diameter_mm), None, None, None),
        CutterGeometry::BullNoseEndmill {
            diameter_mm,
            corner_radius_mm,
            ..
        } => (
            Some((diameter_mm - 2.0 * corner_radius_mm).max(0.0)),
            Some(corner_radius_mm),
            None,
            None,
        ),
        CutterGeometry::BallEndmill { diameter_mm, .. } => {
            (Some(diameter_mm), Some(0.5 * diameter_mm), None, None)
        }
        CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm,
            taper_angle_deg,
            ..
        } => (
            Some(tip_diameter_mm),
            Some(0.5 * tip_diameter_mm),
            Some(taper_angle_deg),
            Some(2.0 * taper_angle_deg),
        ),
        CutterGeometry::ChamferMill {
            tip_diameter_mm,
            included_angle_deg,
            ..
        } => (
            Some(tip_diameter_mm),
            None,
            Some(0.5 * included_angle_deg),
            Some(included_angle_deg),
        ),
        CutterGeometry::TwistDrill {
            point_angle_deg, ..
        } => (
            Some(0.0),
            None,
            Some(0.5 * point_angle_deg),
            Some(point_angle_deg),
        ),
        CutterGeometry::FaceMill {
            cutting_diameter_mm,
            corner_radius_mm,
            ..
        } => (
            Some(cutting_diameter_mm),
            (corner_radius_mm > 0.0).then_some(corner_radius_mm),
            None,
            None,
        ),
        CutterGeometry::ThreadMill {
            diameter_mm,
            thread_angle_deg,
            ..
        } => (Some(diameter_mm), None, None, Some(thread_angle_deg)),
        CutterGeometry::LollipopEndmill { diameter_mm, .. } => {
            (Some(diameter_mm), Some(0.5 * diameter_mm), None, None)
        }
        CutterGeometry::SlotMill {
            diameter_mm,
            corner_radius_mm,
            ..
        } => (
            Some(diameter_mm),
            (corner_radius_mm > 0.0).then_some(corner_radius_mm),
            None,
            None,
        ),
        CutterGeometry::DovetailCutter {
            diameter_mm,
            side_angle_deg,
            corner_radius_mm,
            ..
        } => (
            Some(diameter_mm),
            (corner_radius_mm > 0.0).then_some(corner_radius_mm),
            Some(side_angle_deg),
            Some(2.0 * side_angle_deg),
        ),
    }
}

fn classify_axial_zone(
    asm: &ToolAssemblyEnvelope,
    env: &AnalyticCutterEnvelope,
    dz_mm: f64,
) -> CutterProfileZone {
    if dz_mm >= asm.stickout_length_mm - 1e-9 {
        return CutterProfileZone::Holder;
    }
    let flute_len = asm.flute_length_mm();
    if asm.has_relieved_neck() {
        let neck_len = asm.neck_length_mm();
        if dz_mm > neck_len + 1e-9 {
            return CutterProfileZone::Shank;
        }
        if dz_mm > flute_len + 1e-9 {
            return CutterProfileZone::Neck;
        }
    } else if dz_mm > flute_len + 1e-9 {
        return CutterProfileZone::Shank;
    }

    match env.shape() {
        CutterEnvelopeShape::TaperedBall { z_tan_mm, .. } => {
            if dz_mm <= z_tan_mm + 1e-9 {
                CutterProfileZone::Tip
            } else {
                CutterProfileZone::Taper
            }
        }
        CutterEnvelopeShape::Conical {
            tip_radius_mm,
            upper_radius_mm,
            tan_half_angle,
            ..
        } => {
            if dz_mm <= 1e-6 {
                CutterProfileZone::Tip
            } else {
                let z_cone_top = ((upper_radius_mm - tip_radius_mm).max(0.0)
                    / tan_half_angle.max(1e-9))
                .min(flute_len);
                if dz_mm <= z_cone_top + 1e-9 {
                    CutterProfileZone::Taper
                } else {
                    CutterProfileZone::Flute
                }
            }
        }
        CutterEnvelopeShape::Dovetail { .. } => {
            if dz_mm <= 1e-6 {
                CutterProfileZone::Tip
            } else {
                CutterProfileZone::Taper
            }
        }
        _ => {
            if dz_mm <= 1e-6 {
                CutterProfileZone::Tip
            } else {
                CutterProfileZone::Flute
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{ToolId, default_starter_tool_library, starter_undercut_tools};

    #[test]
    fn tapered_ball_caliper_reports_tip_taper_angle_and_widened_diameter() {
        let mut tool = default_starter_tool_library().tools.remove(0);
        tool.id = ToolId("tb_1".into());
        tool.tool_number = 11;
        tool.name = "Tapered Ball 2mm 5deg".into();
        tool.geometry = CutterGeometry::TaperedBallEndmill {
            tip_diameter_mm: 2.0,
            taper_angle_deg: 5.0,
            flute_length_mm: 24.0,
            overall_length_mm: 60.0,
            shank_diameter_mm: 6.0,
            flutes: 2,
        };
        tool.stickout_length_mm = 32.0;
        let rep = inspect_tool_profile(&tool, &[0.5, 8.0, 28.0, 35.0]).unwrap();
        assert!((rep.tip_diameter_mm.unwrap() - 2.0).abs() < 1e-6);
        assert!((rep.taper_half_angle_deg.unwrap() - 5.0).abs() < 1e-6);
        assert_eq!(rep.probes[0].zone, CutterProfileZone::Tip);
        assert_eq!(rep.probes[1].zone, CutterProfileZone::Taper);
        assert!(rep.probes[1].diameter_mm > 2.0);
        assert_eq!(rep.probes[2].zone, CutterProfileZone::Shank);
        assert_eq!(rep.probes[3].zone, CutterProfileZone::Holder);
        assert!(rep.holder_steps.len() >= 2);
        assert!((rep.holder_start_z_mm - 32.0).abs() < 1e-6);
    }

    #[test]
    fn relieved_neck_and_all_eleven_cutters_classify_zones_and_reject_negative_dz() {
        let mut tools = default_starter_tool_library().tools;
        tools.extend(starter_undercut_tools());
        for tool in &tools {
            let rep =
                inspect_tool_profile(tool, &[0.0, 1.0, tool.stickout_length_mm + 2.0]).unwrap();
            assert_eq!(rep.probes.len(), 3);
            assert_eq!(rep.probes[2].zone, CutterProfileZone::Holder);
            assert!(rep.holder_steps.len() >= 2);
        }

        let lollipop = crate::starter_lollipop_6mm();
        let rep = inspect_tool_profile(
            &lollipop,
            &[3.0, 12.0, 22.0, lollipop.stickout_length_mm + 1.0],
        )
        .unwrap();
        assert_eq!(rep.probes[0].zone, CutterProfileZone::Flute);
        assert_eq!(rep.probes[1].zone, CutterProfileZone::Neck);
        assert_eq!(rep.probes[2].zone, CutterProfileZone::Shank);
        assert_eq!(rep.probes[3].zone, CutterProfileZone::Holder);

        assert!(matches!(
            inspect_tool_profile(&lollipop, &[-0.5]),
            Err(ToolCaliperError::NegativeAxialHeight { .. })
        ));
        assert!(matches!(
            inspect_tool_profile(&lollipop, &[f64::NAN]),
            Err(ToolCaliperError::NonFiniteAxialHeight)
        ));
    }
}
