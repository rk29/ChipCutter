//! Pure load-time drift detection between a loaded [`ProjectDocument`] and the active global
//! tool library / machine setup (`chip-project`).
//!
//! Projects always embed self-contained tool and machine-derived setup copies. When a user edits
//! their global tool library or custom machine profile, previously saved projects remain
//! untouched on load; [`detect_machine_library_drift`] computes a deterministic, serializable
//! diff so Desktop GUI can prompt the user to explicitly re-sync or keep project values, and
//! CLI/MCP can report drift non-destructively.

use chip_machines::MachineDefinition;
use chip_tools::{CutterGeometry, CuttingPreset, Tool, ToolId, ToolLibrary};
use serde::{Deserialize, Serialize};

use crate::document::ProjectDocument;

/// Canonical floating-point comparison tolerance (`mm`, `RPM`, `mm/min`, `deg`) used to suppress
/// formatting noise when comparing embedded project values against the machine setup library.
pub const MACHINE_DRIFT_FLOAT_TOL: f64 = 1e-6;

/// Single tool-level drift entry comparing an embedded project tool against the matching ID in
/// the current global tool library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDriftEntry {
    pub tool_id: ToolId,
    pub tool_name: String,
    pub changed_fields: Vec<String>,
    pub details: Vec<String>,
}

/// Single machine-derived project field that differs from the resolved active [`MachineDefinition`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineFieldDriftEntry {
    pub field: String,
    pub project_value: String,
    pub machine_value: String,
}

/// Structured, serializable report of differences between a loaded [`ProjectDocument`] and the
/// current global tool library / active [`MachineDefinition`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineLibraryDriftReport {
    pub machine_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_drifts: Vec<ToolDriftEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub machine_field_drifts: Vec<MachineFieldDriftEntry>,
}

impl MachineLibraryDriftReport {
    /// Returns `true` when every matching tool and machine-derived project field agrees with
    /// the current machine setup.
    pub fn is_empty(&self) -> bool {
        self.tool_drifts.is_empty() && self.machine_field_drifts.is_empty()
    }

    /// Returns the list of drifting [`ToolId`]s in deterministic order.
    pub fn drifting_tool_ids(&self) -> Vec<ToolId> {
        self.tool_drifts.iter().map(|d| d.tool_id.clone()).collect()
    }
}

#[inline]
fn float_differs(a: f64, b: f64) -> bool {
    if a.is_nan() && b.is_nan() {
        return false;
    }
    (a - b).abs() > MACHINE_DRIFT_FLOAT_TOL
}

#[inline]
fn opt_float_differs(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => float_differs(x, y),
        (None, None) => false,
        _ => true,
    }
}

fn push_f64_diff(
    fields: &mut Vec<String>,
    details: &mut Vec<String>,
    field: &str,
    proj: f64,
    glob: f64,
) {
    if float_differs(proj, glob) {
        fields.push(field.to_string());
        details.push(format!("{field}: {proj:.4} -> {glob:.4}"));
    }
}

fn push_u32_diff(
    fields: &mut Vec<String>,
    details: &mut Vec<String>,
    field: &str,
    proj: u32,
    glob: u32,
) {
    if proj != glob {
        fields.push(field.to_string());
        details.push(format!("{field}: {proj} -> {glob}"));
    }
}

fn diff_geometry(
    proj: &CutterGeometry,
    glob: &CutterGeometry,
    fields: &mut Vec<String>,
    details: &mut Vec<String>,
) {
    if proj.kind() != glob.kind() {
        fields.push("geometry.kind".to_string());
        details.push(format!(
            "geometry.kind: {} -> {}",
            proj.kind().label(),
            glob.kind().label()
        ));
        return;
    }

    match (proj, glob) {
        (
            CutterGeometry::FlatEndmill {
                diameter_mm: d1,
                flute_length_mm: fl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::FlatEndmill {
                diameter_mm: d2,
                flute_length_mm: fl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        )
        | (
            CutterGeometry::BallEndmill {
                diameter_mm: d1,
                flute_length_mm: fl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::BallEndmill {
                diameter_mm: d2,
                flute_length_mm: fl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "diameter_mm", *d1, *d2);
            push_f64_diff(fields, details, "flute_length_mm", *fl1, *fl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        (
            CutterGeometry::BullNoseEndmill {
                diameter_mm: d1,
                corner_radius_mm: cr1,
                flute_length_mm: fl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::BullNoseEndmill {
                diameter_mm: d2,
                corner_radius_mm: cr2,
                flute_length_mm: fl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "diameter_mm", *d1, *d2);
            push_f64_diff(fields, details, "corner_radius_mm", *cr1, *cr2);
            push_f64_diff(fields, details, "flute_length_mm", *fl1, *fl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        (
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: td1,
                taper_angle_deg: ta1,
                flute_length_mm: fl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::TaperedBallEndmill {
                tip_diameter_mm: td2,
                taper_angle_deg: ta2,
                flute_length_mm: fl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "tip_diameter_mm", *td1, *td2);
            push_f64_diff(fields, details, "taper_angle_deg", *ta1, *ta2);
            push_f64_diff(fields, details, "flute_length_mm", *fl1, *fl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        (
            CutterGeometry::ChamferMill {
                diameter_mm: d1,
                tip_diameter_mm: td1,
                included_angle_deg: ia1,
                flute_length_mm: fl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::ChamferMill {
                diameter_mm: d2,
                tip_diameter_mm: td2,
                included_angle_deg: ia2,
                flute_length_mm: fl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "diameter_mm", *d1, *d2);
            push_f64_diff(fields, details, "tip_diameter_mm", *td1, *td2);
            push_f64_diff(fields, details, "included_angle_deg", *ia1, *ia2);
            push_f64_diff(fields, details, "flute_length_mm", *fl1, *fl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        (
            CutterGeometry::TwistDrill {
                diameter_mm: d1,
                point_angle_deg: pa1,
                flute_length_mm: fl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::TwistDrill {
                diameter_mm: d2,
                point_angle_deg: pa2,
                flute_length_mm: fl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "diameter_mm", *d1, *d2);
            push_f64_diff(fields, details, "point_angle_deg", *pa1, *pa2);
            push_f64_diff(fields, details, "flute_length_mm", *fl1, *fl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        (
            CutterGeometry::FaceMill {
                cutting_diameter_mm: cd1,
                outside_diameter_mm: od1,
                corner_radius_mm: cr1,
                flute_length_mm: fl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::FaceMill {
                cutting_diameter_mm: cd2,
                outside_diameter_mm: od2,
                corner_radius_mm: cr2,
                flute_length_mm: fl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "cutting_diameter_mm", *cd1, *cd2);
            push_f64_diff(fields, details, "outside_diameter_mm", *od1, *od2);
            push_f64_diff(fields, details, "corner_radius_mm", *cr1, *cr2);
            push_f64_diff(fields, details, "flute_length_mm", *fl1, *fl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        (
            CutterGeometry::ThreadMill {
                diameter_mm: d1,
                neck_diameter_mm: nd1,
                neck_length_mm: nl1,
                pitch_mm: p1,
                teeth_count: tc1,
                thread_angle_deg: ta1,
                flute_length_mm: fl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::ThreadMill {
                diameter_mm: d2,
                neck_diameter_mm: nd2,
                neck_length_mm: nl2,
                pitch_mm: p2,
                teeth_count: tc2,
                thread_angle_deg: ta2,
                flute_length_mm: fl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "diameter_mm", *d1, *d2);
            push_f64_diff(fields, details, "neck_diameter_mm", *nd1, *nd2);
            push_f64_diff(fields, details, "neck_length_mm", *nl1, *nl2);
            push_f64_diff(fields, details, "pitch_mm", *p1, *p2);
            push_u32_diff(fields, details, "teeth_count", *tc1, *tc2);
            push_f64_diff(fields, details, "thread_angle_deg", *ta1, *ta2);
            push_f64_diff(fields, details, "flute_length_mm", *fl1, *fl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        (
            CutterGeometry::LollipopEndmill {
                diameter_mm: d1,
                neck_diameter_mm: nd1,
                neck_length_mm: nl1,
                flute_length_mm: fl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::LollipopEndmill {
                diameter_mm: d2,
                neck_diameter_mm: nd2,
                neck_length_mm: nl2,
                flute_length_mm: fl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "diameter_mm", *d1, *d2);
            push_f64_diff(fields, details, "neck_diameter_mm", *nd1, *nd2);
            push_f64_diff(fields, details, "neck_length_mm", *nl1, *nl2);
            push_f64_diff(fields, details, "flute_length_mm", *fl1, *fl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        (
            CutterGeometry::SlotMill {
                diameter_mm: d1,
                cutting_thickness_mm: ct1,
                corner_radius_mm: cr1,
                neck_diameter_mm: nd1,
                neck_length_mm: nl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::SlotMill {
                diameter_mm: d2,
                cutting_thickness_mm: ct2,
                corner_radius_mm: cr2,
                neck_diameter_mm: nd2,
                neck_length_mm: nl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "diameter_mm", *d1, *d2);
            push_f64_diff(fields, details, "cutting_thickness_mm", *ct1, *ct2);
            push_f64_diff(fields, details, "corner_radius_mm", *cr1, *cr2);
            push_f64_diff(fields, details, "neck_diameter_mm", *nd1, *nd2);
            push_f64_diff(fields, details, "neck_length_mm", *nl1, *nl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        (
            CutterGeometry::DovetailCutter {
                diameter_mm: d1,
                side_angle_deg: sa1,
                cutting_height_mm: ch1,
                corner_radius_mm: cr1,
                neck_diameter_mm: nd1,
                neck_length_mm: nl1,
                overall_length_mm: oal1,
                shank_diameter_mm: sd1,
                flutes: f1,
            },
            CutterGeometry::DovetailCutter {
                diameter_mm: d2,
                side_angle_deg: sa2,
                cutting_height_mm: ch2,
                corner_radius_mm: cr2,
                neck_diameter_mm: nd2,
                neck_length_mm: nl2,
                overall_length_mm: oal2,
                shank_diameter_mm: sd2,
                flutes: f2,
            },
        ) => {
            push_f64_diff(fields, details, "diameter_mm", *d1, *d2);
            push_f64_diff(fields, details, "side_angle_deg", *sa1, *sa2);
            push_f64_diff(fields, details, "cutting_height_mm", *ch1, *ch2);
            push_f64_diff(fields, details, "corner_radius_mm", *cr1, *cr2);
            push_f64_diff(fields, details, "neck_diameter_mm", *nd1, *nd2);
            push_f64_diff(fields, details, "neck_length_mm", *nl1, *nl2);
            push_f64_diff(fields, details, "overall_length_mm", *oal1, *oal2);
            push_f64_diff(fields, details, "shank_diameter_mm", *sd1, *sd2);
            push_u32_diff(fields, details, "flutes", *f1, *f2);
        }
        _ => {}
    }
}

fn presets_differ(a: &CuttingPreset, b: &CuttingPreset) -> bool {
    a.name != b.name
        || a.material != b.material
        || a.material_id != b.material_id
        || float_differs(a.spindle_rpm, b.spindle_rpm)
        || float_differs(a.surface_speed_m_min, b.surface_speed_m_min)
        || float_differs(a.cutting_feed_mm_min, b.cutting_feed_mm_min)
        || float_differs(a.chipload_mm_tooth, b.chipload_mm_tooth)
        || float_differs(a.lead_feed_mm_min, b.lead_feed_mm_min)
        || float_differs(a.ramp_feed_mm_min, b.ramp_feed_mm_min)
        || float_differs(a.plunge_feed_mm_min, b.plunge_feed_mm_min)
        || float_differs(a.default_stepdown_mm, b.default_stepdown_mm)
        || float_differs(a.default_stepover_mm, b.default_stepover_mm)
        || opt_float_differs(a.optimal_load_mm, b.optimal_load_mm)
        || a.coolant_override != b.coolant_override
}

fn diff_tool(proj: &Tool, glob: &Tool) -> Option<ToolDriftEntry> {
    let mut fields = Vec::new();
    let mut details = Vec::new();

    if proj.name != glob.name {
        fields.push("name".to_string());
        details.push(format!("name: '{}' -> '{}'", proj.name, glob.name));
    }
    push_u32_diff(
        &mut fields,
        &mut details,
        "tool_number",
        proj.tool_number,
        glob.tool_number,
    );
    push_u32_diff(
        &mut fields,
        &mut details,
        "length_offset_number",
        proj.length_offset_number,
        glob.length_offset_number,
    );
    push_u32_diff(
        &mut fields,
        &mut details,
        "diameter_offset_number",
        proj.diameter_offset_number,
        glob.diameter_offset_number,
    );
    if proj.spindle_direction != glob.spindle_direction {
        fields.push("spindle_direction".to_string());
        details.push(format!(
            "spindle_direction: {:?} -> {:?}",
            proj.spindle_direction, glob.spindle_direction
        ));
    }
    if proj.default_coolant != glob.default_coolant {
        fields.push("default_coolant".to_string());
        details.push(format!(
            "default_coolant: {:?} -> {:?}",
            proj.default_coolant, glob.default_coolant
        ));
    }
    push_f64_diff(
        &mut fields,
        &mut details,
        "stickout_length_mm",
        proj.stickout_length_mm,
        glob.stickout_length_mm,
    );

    diff_geometry(&proj.geometry, &glob.geometry, &mut fields, &mut details);

    // Compare cutting presets deterministically by ID.
    for gp in &glob.presets {
        match proj.presets.iter().find(|pp| pp.id == gp.id) {
            None => {
                fields.push(format!("preset.{}.added", gp.id));
                details.push(format!("preset '{}': added in machine library", gp.id));
            }
            Some(pp) if presets_differ(pp, gp) => {
                fields.push(format!("preset.{}", gp.id));
                details.push(format!(
                    "preset '{}': RPM {:.0}->{:.0}, feed {:.0}->{:.0} mm/min",
                    gp.id,
                    pp.spindle_rpm,
                    gp.spindle_rpm,
                    pp.cutting_feed_mm_min,
                    gp.cutting_feed_mm_min
                ));
            }
            Some(_) => {}
        }
    }
    for pp in &proj.presets {
        if !glob.presets.iter().any(|gp| gp.id == pp.id) {
            fields.push(format!("preset.{}.removed", pp.id));
            details.push(format!("preset '{}': removed in machine library", pp.id));
        }
    }

    if fields.is_empty() {
        None
    } else {
        Some(ToolDriftEntry {
            tool_id: proj.id.clone(),
            tool_name: proj.name.clone(),
            changed_fields: fields,
            details,
        })
    }
}

/// Computes pure, deterministic drift between a loaded [`ProjectDocument`] and the current global
/// [`ToolLibrary`] + resolved active [`MachineDefinition`].
///
/// - **Tool drift:** compares every embedded project tool in `doc.tools` whose [`ToolId`] exists
///   in `global_tools` (ignoring project-only custom tools absent from `global_tools`) using
///   [`MACHINE_DRIFT_FLOAT_TOL`] (`1e-6`).
/// - **Machine drift:** when `active_machine` is provided and matches `doc.effective_machine_id()`,
///   compares project-local machine-derived setup settings (active setup post-processor profile
///   and rotary chuck availability/dimensions) against `active_machine`.
pub fn detect_machine_library_drift(
    doc: &ProjectDocument,
    global_tools: &ToolLibrary,
    active_machine: Option<&MachineDefinition>,
) -> MachineLibraryDriftReport {
    let machine_id = doc.effective_machine_id().to_string();
    let mut tool_drifts = Vec::new();
    for proj_tool in &doc.tools {
        if let Some(glob_tool) = global_tools.tool(&proj_tool.id)
            && let Some(entry) = diff_tool(proj_tool, glob_tool)
        {
            tool_drifts.push(entry);
        }
    }

    let mut machine_field_drifts = Vec::new();
    if let Some(machine) = active_machine
        && machine.id.eq_ignore_ascii_case(&machine_id)
    {
        for setup in &doc.setups {
            if !setup.rotary.is_disabled() {
                if let Some(rot) = &machine.rotary {
                    if let Some(post4) = &rot.default_post_profile_4axis
                        && !setup.post_profile.eq_ignore_ascii_case(post4)
                    {
                        machine_field_drifts.push(MachineFieldDriftEntry {
                            field: format!("setup.{}.post_profile", setup.id),
                            project_value: setup.post_profile.clone(),
                            machine_value: post4.clone(),
                        });
                    }
                    let proj_d = setup.rotary.chuck_diameter.value_mm;
                    if float_differs(proj_d, rot.chuck_diameter_mm) {
                        machine_field_drifts.push(MachineFieldDriftEntry {
                            field: format!("setup.{}.rotary.chuck_diameter_mm", setup.id),
                            project_value: format!("{proj_d:.3} mm"),
                            machine_value: format!("{:.3} mm", rot.chuck_diameter_mm),
                        });
                    }
                    let proj_l = setup.rotary.chuck_length.value_mm;
                    if float_differs(proj_l, rot.chuck_length_mm) {
                        machine_field_drifts.push(MachineFieldDriftEntry {
                            field: format!("setup.{}.rotary.chuck_length_mm", setup.id),
                            project_value: format!("{proj_l:.3} mm"),
                            machine_value: format!("{:.3} mm", rot.chuck_length_mm),
                        });
                    }
                } else {
                    machine_field_drifts.push(MachineFieldDriftEntry {
                        field: format!("setup.{}.rotary", setup.id),
                        project_value: "enabled".to_string(),
                        machine_value: "disabled (3-axis machine)".to_string(),
                    });
                }
            } else if !setup
                .post_profile
                .eq_ignore_ascii_case(&machine.default_post_profile)
            {
                machine_field_drifts.push(MachineFieldDriftEntry {
                    field: format!("setup.{}.post_profile", setup.id),
                    project_value: setup.post_profile.clone(),
                    machine_value: machine.default_post_profile.clone(),
                });
            }
        }
    }

    MachineLibraryDriftReport {
        machine_id,
        tool_drifts,
        machine_field_drifts,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use chip_cam::{Setup, WorkOffsetSlot};
    use chip_machines::builtin_generic_machine;
    use chip_math::{DisplayUnit, ParamLength};
    use chip_tools::{CoolantMode, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec};

    fn make_tool(id: &str, diameter_mm: f64, rpm: f64) -> Tool {
        let mut preset = CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "alu",
            name: "Aluminum",
            material: "Aluminum 6061-T6",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.04,
            default_stepdown_mm: 2.0,
            default_stepover_mm: 2.0,
            coolant_override: None,
        });
        preset.spindle_rpm = rpm;
        Tool {
            id: ToolId(id.to_string()),
            tool_number: 1,
            length_offset_number: 1,
            diameter_offset_number: 1,
            name: "Shop Endmill".to_string(),
            vendor: None,
            product_id: None,
            native_unit: DisplayUnit::Millimeter,
            spindle_direction: SpindleDirection::Cw,
            default_coolant: CoolantMode::Flood,
            stickout_length_mm: 25.0,
            geometry: CutterGeometry::FlatEndmill {
                diameter_mm,
                flute_length_mm: 16.0,
                overall_length_mm: 50.0,
                shank_diameter_mm: diameter_mm,
                flutes: 3,
            },
            presets: vec![preset],
        }
    }

    #[test]
    fn no_drift_within_float_tolerance_and_ignores_project_only_tools() {
        let machine = builtin_generic_machine();
        let mut doc = ProjectDocument::new("Clean Project");
        doc.setups.clear();
        doc.machine_id = Some(machine.id.clone());
        let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
        setup.post_profile = machine.default_post_profile.clone();
        doc.setups.push(setup);

        let shared = make_tool("user_flat_6", 6.0, 12_000.0);
        let project_only = make_tool("proj_only_custom", 4.0, 18_000.0);
        doc.tools = vec![shared.clone(), project_only];

        let mut global_shared = shared;
        global_shared.stickout_length_mm += 5e-7; // strictly inside 1e-6 tolerance
        let global_lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "Global".to_string(),
            tools: vec![global_shared],
        };

        let report = detect_machine_library_drift(&doc, &global_lib, Some(&machine));
        assert!(
            report.is_empty(),
            "expected empty drift report, got {report:?}"
        );
    }

    #[test]
    fn detects_tool_geometry_preset_and_machine_field_drift() {
        let mut machine = builtin_generic_machine();
        machine.id = "shop-mill".to_string();
        machine.is_builtin = false;
        machine.default_post_profile = "linuxcnc".to_string();

        let mut doc = ProjectDocument::new("Drifted Project");
        doc.setups.clear();
        doc.machine_id = Some("shop-mill".to_string());
        let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
        setup.post_profile = "grbl".to_string();
        doc.setups.push(setup);

        let proj_tool = make_tool("user_flat_6", 6.0, 12_000.0);
        doc.tools = vec![proj_tool];

        let mut glob_tool = make_tool("user_flat_6", 6.35, 16_000.0);
        glob_tool.stickout_length_mm = 30.0;
        let global_lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "Global".to_string(),
            tools: vec![glob_tool],
        };

        let report = detect_machine_library_drift(&doc, &global_lib, Some(&machine));
        assert!(!report.is_empty());
        assert_eq!(report.tool_drifts.len(), 1);
        let td = &report.tool_drifts[0];
        assert_eq!(td.tool_id.0, "user_flat_6");
        assert!(td.changed_fields.iter().any(|f| f == "diameter_mm"));
        assert!(td.changed_fields.iter().any(|f| f == "stickout_length_mm"));
        assert!(td.changed_fields.iter().any(|f| f == "preset.alu"));

        assert_eq!(report.machine_field_drifts.len(), 1);
        assert_eq!(
            report.machine_field_drifts[0].field,
            "setup.s1.post_profile"
        );
        assert_eq!(report.machine_field_drifts[0].project_value, "grbl");
        assert_eq!(report.machine_field_drifts[0].machine_value, "linuxcnc");
    }

    #[test]
    fn detects_rotary_chuck_drift_against_machine_rotary_defaults() {
        let mut machine = chip_machines::builtin_carvera_machine();
        machine.id = "shop-4axis".to_string();
        machine.is_builtin = false;
        if let Some(rot) = machine.rotary.as_mut() {
            rot.chuck_diameter_mm = 72.0;
            rot.chuck_length_mm = 45.0;
        }

        let mut doc = ProjectDocument::new("Rotary Drift");
        doc.setups.clear();
        doc.machine_id = Some("shop-4axis".to_string());
        let mut setup = Setup::new("s1", "Rotary Setup", WorkOffsetSlot::G54);
        setup.post_profile = "carvera_4axis".to_string();
        setup.rotary.mode = chip_cam::RotaryDriveMode::Indexed3Plus1;
        setup.rotary.chuck_diameter = ParamLength::from_mm(60.0);
        setup.rotary.chuck_length = ParamLength::from_mm(45.0);
        doc.setups.push(setup);

        let empty_lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "Global".to_string(),
            tools: Vec::new(),
        };
        let report = detect_machine_library_drift(&doc, &empty_lib, Some(&machine));
        assert!(!report.is_empty());
        assert!(
            report
                .machine_field_drifts
                .iter()
                .any(|d| d.field == "setup.s1.rotary.chuck_diameter_mm")
        );
    }
}
