//! JSON DTO schemas, CLI enum argument mappers, stdout text parsers, and domain converters
//! shared across [`super::CliDriver`] submodules.

use std::collections::BTreeMap;

use chip_cad::{FaceId, MeasureSnapTarget, MeasurementResult, MeshUnitKind};
use chip_cam::{
    FixturePlatePreset, GeneratedToolpath, PinWcsZDatum, ProbedPinDatumSummary, ReachIssueKind,
    ReachSeverity, RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, StockAxis,
};
use chip_machines::MachineDefinition;
use chip_math::{DVec2, DVec3};
use chip_post::PostProfile;
use chip_project::{ProjectMachinabilityReport, ValidationDiagnostic};
use chip_sim::{SimDiagnostic, SimEngineKind, SimResolution};
use chip_sketch::{HersheyFontKind, VectorImportUnits};
use chip_stock::StockErrorReport;
use chip_tools::{CuttingPreset, FusionImportError};
use serde::{Deserialize, Serialize};

use crate::driver::{
    DriverRayProbeResult, DriverRaySpan, DriverRotaryZoneMetrics, DriverSimResult,
    DriverSmoothPreviewSummary, DriverTabCheck, DriverTabVerification,
};

#[derive(Debug, Deserialize)]
pub(super) struct ValidateReportCliJson {
    pub(super) passed: bool,
    pub(super) diagnostics: Vec<ValidationDiagnostic>,
    #[serde(default)]
    pub(super) physics: Option<ProjectMachinabilityReport>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SmoothPreviewCliJson {
    pub(super) raw_vertex_count: usize,
    pub(super) raw_triangle_count: usize,
    pub(super) raw_non_flat_quad_count: usize,
    pub(super) smoothed_vertex_count: usize,
    pub(super) smoothed_triangle_count: usize,
    pub(super) smoothed_non_flat_quad_count: usize,
    pub(super) volume_before_mm3: f64,
    pub(super) volume_after_mm3: f64,
    pub(super) volume_delta_mm3: f64,
    pub(super) metrology_invariant: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct RaySpanCliJson {
    pub(super) t_enter: f64,
    pub(super) t_exit: f64,
    pub(super) length_mm: f64,
    pub(super) entry_wcs: [f64; 3],
    pub(super) exit_wcs: [f64; 3],
}

#[derive(Debug, Deserialize)]
pub(super) struct RayProbeResultCliJson {
    pub(super) origin_wcs: [f64; 3],
    pub(super) dir_wcs: [f64; 3],
    pub(super) hit: bool,
    pub(super) span_count: usize,
    #[serde(default)]
    pub(super) spans: Vec<RaySpanCliJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TabCheckCliJson {
    pub(super) op_id: String,
    pub(super) op_name: String,
    pub(super) tab_index: usize,
    pub(super) expected_min_bridge_z_wcs: f64,
    pub(super) actual_bridge_z_wcs: f64,
    pub(super) adjacent_kerf_z_wcs: f64,
    pub(super) intact: bool,
    #[serde(default)]
    pub(super) detail: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TabVerificationCliJson {
    pub(super) total_tabs: usize,
    pub(super) intact_tabs: usize,
    pub(super) failed_tabs: usize,
    pub(super) passed: bool,
    #[serde(default)]
    pub(super) checks: Vec<TabCheckCliJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RotaryZoneMetricsCliJson {
    pub(super) sample_count: usize,
    pub(super) rms_mm: f64,
    pub(super) signed_bias_mm: f64,
    pub(super) max_gouge_mm: f64,
    pub(super) in_tol_pct: f64,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct SimBackendCliJson {
    #[serde(default)]
    pub(super) is_gpu: bool,
    #[serde(default)]
    pub(super) name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct SetupSimReportCliJson {
    #[serde(default)]
    pub(super) setup_id: String,
    #[serde(default)]
    pub(super) setup_name: String,
    #[serde(default)]
    pub(super) engine: Option<SimEngineKind>,
    #[serde(default)]
    pub(super) carried_over_from_setup: Option<String>,
    #[serde(default)]
    pub(super) stock_kind: String,
    #[serde(default)]
    pub(super) backend: SimBackendCliJson,
    pub(super) initial_stock_volume_mm3: f64,
    #[serde(default)]
    pub(super) starting_stock_volume_mm3: Option<f64>,
    pub(super) remaining_stock_volume_mm3: f64,
    pub(super) removed_volume_mm3: f64,
    #[serde(default)]
    pub(super) total_time_sec: f64,
    #[serde(default)]
    pub(super) cutting_time_sec: f64,
    #[serde(default)]
    pub(super) rapid_time_sec: f64,
    #[serde(default)]
    pub(super) tool_change_time_sec: f64,
    pub(super) critical_error_count: usize,
    pub(super) warning_count: usize,
    #[serde(default)]
    pub(super) diagnostics: Vec<SimDiagnostic>,
    #[serde(default)]
    pub(super) error_report: Option<StockErrorReport>,
    #[serde(default)]
    pub(super) surface_finish_report: Option<chip_sim::SurfaceFinishReport>,
    #[serde(default)]
    pub(super) smooth_preview: Option<SmoothPreviewCliJson>,
    #[serde(default)]
    pub(super) ray_probes: Vec<RayProbeResultCliJson>,
    #[serde(default)]
    pub(super) tab_verification: Option<TabVerificationCliJson>,
    #[serde(default)]
    pub(super) rotary_zone_metrics: Option<RotaryZoneMetricsCliJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ProjectSimReportCliJson {
    pub(super) passed: bool,
    pub(super) setups: Vec<SetupSimReportCliJson>,
    #[serde(default)]
    pub(super) cumulative_error_report: Option<StockErrorReport>,
}

#[derive(Debug, Deserialize)]
pub(super) struct BuildFileSummaryCliJson {
    pub(super) filename: String,
    pub(super) line_count: usize,
    pub(super) max_line_chars: usize,
    pub(super) tool_numbers: Vec<u32>,
    pub(super) operation_names: Vec<String>,
    pub(super) est_time_sec: f64,
    #[serde(default)]
    pub(super) warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct BuildSummaryCliJson {
    pub(super) files: Vec<BuildFileSummaryCliJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct GenerateErrorCliJson {
    pub(super) scope: String,
    pub(super) message: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct GenerateReportCliJson {
    pub(super) passed: bool,
    #[serde(default)]
    pub(super) errors: Vec<GenerateErrorCliJson>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ClExportSetupCliJson {
    pub(super) setup_id: String,
    pub(super) setup_name: String,
    pub(super) operation_ids: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ClExportOperationCliJson {
    pub(super) setup_id: String,
    pub(super) setup_name: String,
    pub(super) op_id: String,
    pub(super) op_name: String,
    pub(super) op_kind: String,
    pub(super) toolpath: GeneratedToolpath,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ClExportBundleCliJson {
    pub(super) schema_version: u32,
    pub(super) project_name: String,
    pub(super) setups: Vec<ClExportSetupCliJson>,
    pub(super) operations: BTreeMap<String, ClExportOperationCliJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct OpEditCliJson {
    #[serde(default)]
    pub(super) invalidated_op_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum MeasurePayloadCliJson {
    SingleCylinder {
        face_id: u32,
        is_internal: bool,
        diameter_mm: f64,
        depth_mm: f64,
        center_wcs: [f64; 3],
        axis_wcs: [f64; 3],
        top_z_wcs: f64,
        bottom_z_wcs: f64,
    },
    SinglePlane {
        face_id: u32,
        point_wcs: [f64; 3],
        normal_wcs: [f64; 3],
        z_wcs: f64,
        area_mm2: f64,
    },
    SinglePoint {
        pos_wcs: [f64; 3],
    },
    ParallelPlanes {
        p1_wcs: [f64; 3],
        p2_wcs: [f64; 3],
        normal_wcs: [f64; 3],
        perpendicular_gap_mm: f64,
        distance_3d_mm: f64,
        delta_z_wcs: f64,
        is_horizontal: bool,
    },
    AngledPlanes {
        p1_wcs: [f64; 3],
        p2_wcs: [f64; 3],
        normal1_wcs: [f64; 3],
        normal2_wcs: [f64; 3],
        acute_angle_deg: f64,
        supplementary_angle_deg: f64,
        intersection_dir_wcs: [f64; 3],
    },
    CylinderToCylinder {
        c1_wcs: [f64; 3],
        c2_wcs: [f64; 3],
        diameter1_mm: f64,
        diameter2_mm: f64,
        center_distance_3d_mm: f64,
        center_distance_xy_mm: f64,
        #[serde(default)]
        perpendicular_pitch_mm: Option<f64>,
        delta_wcs: [f64; 3],
        #[serde(default)]
        min_wall_thickness_mm: Option<f64>,
        parallel_axes: bool,
    },
    PointToPlane {
        point_wcs: [f64; 3],
        plane_point_wcs: [f64; 3],
        plane_normal_wcs: [f64; 3],
        signed_distance_mm: f64,
        abs_distance_mm: f64,
        delta_z_wcs: f64,
    },
    PointToPoint {
        p1_wcs: [f64; 3],
        p2_wcs: [f64; 3],
        distance_3d_mm: f64,
        distance_xy_mm: f64,
        delta_wcs: [f64; 3],
    },
}

#[derive(Debug, Deserialize)]
pub(super) struct MeasureReportCliJson {
    pub(super) measurement: MeasurePayloadCliJson,
}

#[derive(Debug, Deserialize)]
pub(super) struct ReachFaceIssueCliJson {
    pub(super) face_id: Option<u32>,
    pub(super) kind: String,
    pub(super) severity: String,
    pub(super) measured_value_mm: f64,
    pub(super) limit_value_mm: f64,
    pub(super) detail: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ReachEdgeIssueCliJson {
    pub(super) edge_id: Option<u32>,
    pub(super) kind: String,
    pub(super) severity: String,
    pub(super) measured_value_mm: f64,
    pub(super) limit_value_mm: f64,
    pub(super) detail: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ReachReportCliJson {
    pub(super) tool_name: String,
    pub(super) tool_diameter_mm: f64,
    pub(super) tool_flute_length_mm: f64,
    pub(super) tool_effective_reach_mm: f64,
    pub(super) tool_stickout_length_mm: f64,
    #[serde(default)]
    pub(super) min_internal_radius_mm: Option<f64>,
    pub(super) has_sharp_internal_corners: bool,
    pub(super) max_feature_depth_mm: f64,
    pub(super) amber_count: usize,
    pub(super) crimson_count: usize,
    pub(super) tight_corner_count: usize,
    pub(super) narrow_slot_count: usize,
    pub(super) flute_exceeded_count: usize,
    pub(super) stickout_exceeded_count: usize,
    #[serde(default)]
    pub(super) face_issues: Vec<ReachFaceIssueCliJson>,
    #[serde(default)]
    pub(super) edge_issues: Vec<ReachEdgeIssueCliJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct AdvisorFixReportCliJson {
    pub(super) applied_count: usize,
    pub(super) after_report: ProjectMachinabilityReport,
}

#[derive(Debug, Deserialize)]
pub(super) struct RadialThinningCliJson {
    pub(super) thinning_active: bool,
    pub(super) thickness_ratio: f64,
    pub(super) actual_hex_mm: f64,
    pub(super) compensated_feed_mm_min: f64,
    pub(super) uncapped_hint_feed_mm_min: f64,
}

#[derive(Debug, Deserialize)]
pub(super) struct ToolsCalcCliJson {
    pub(super) surface_speed_m_min: f64,
    pub(super) spindle_rpm: f64,
    pub(super) chipload_mm_tooth: f64,
    pub(super) cutting_feed_mm_min: f64,
    pub(super) lead_feed_mm_min: f64,
    pub(super) ramp_feed_mm_min: f64,
    pub(super) plunge_feed_mm_min: f64,
    #[serde(default)]
    pub(super) radial_thinning: Option<RadialThinningCliJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct MatchPresetCliJson {
    #[serde(default)]
    pub(super) matched_preset: Option<CuttingPreset>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ToolsAddPresetCliJson {
    pub(super) preset: CuttingPreset,
}

#[derive(Debug, Deserialize)]
pub(super) struct ToolsListRowCliJson {
    pub(super) id: String,
    pub(super) kind: String,
    pub(super) preferred: bool,
    pub(super) origin: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ToolsListCliJson {
    pub(super) preferred_count: usize,
    pub(super) tools: Vec<ToolsListRowCliJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct PostProfileCliJson {
    pub(super) is_builtin: bool,
    #[serde(flatten)]
    pub(super) profile: PostProfile,
}

#[derive(Debug, Deserialize)]
pub(super) struct MachineCliJson {
    pub(super) is_builtin: bool,
    #[serde(flatten)]
    pub(super) machine: MachineDefinition,
}

#[derive(Debug, Deserialize)]
pub(super) struct AabbCliJson {
    pub(super) min: [f64; 3],
    pub(super) max: [f64; 3],
}

#[derive(Debug, Deserialize)]
pub(super) struct FrameCliJson {
    pub(super) origin_world_mm: [f64; 3],
    pub(super) x_axis: [f64; 3],
    pub(super) y_axis: [f64; 3],
    pub(super) z_axis: [f64; 3],
}

#[derive(Debug, Deserialize)]
pub(super) struct RotaryEnvelopeCliJson {
    pub(super) mode: RotaryDriveMode,
    pub(super) axis: RotaryAxisKind,
    pub(super) direction: RotaryDirection,
    pub(super) axis_letter: char,
    pub(super) center_wcs: [f64; 3],
    pub(super) stock_u_min_mm: f64,
    pub(super) stock_u_max_mm: f64,
    pub(super) stock_outer_radius_mm: f64,
    pub(super) clearance_radius_mm: f64,
    pub(super) chuck_end_positive: bool,
    pub(super) chuck_u_min_mm: f64,
    pub(super) chuck_u_max_mm: f64,
    pub(super) chuck_radius_mm: f64,
    pub(super) unwind_mode: RotaryUnwindMode,
}

#[derive(Debug, Deserialize)]
pub(super) struct StockCylinderCliJson {
    pub(super) axis: StockAxis,
    pub(super) center_wcs: [f64; 3],
    pub(super) radius_mm: f64,
    pub(super) min_axial_mm: f64,
    pub(super) max_axial_mm: f64,
}

#[derive(Debug, Deserialize)]
pub(super) struct SetupInspectCliJson {
    pub(super) wcs_frame: FrameCliJson,
    pub(super) stock_aabb_wcs: AabbCliJson,
    #[serde(default)]
    pub(super) stock_cylinder: Option<StockCylinderCliJson>,
    pub(super) model_aabb_wcs: AabbCliJson,
    pub(super) clearance_z_wcs: f64,
    pub(super) retract_z_wcs: f64,
    #[serde(default)]
    pub(super) rotary_envelope: Option<RotaryEnvelopeCliJson>,
    #[serde(default)]
    pub(super) probed_pin_datum: Option<ProbedPinDatumSummary>,
}

#[derive(Debug, Deserialize)]
pub(super) struct AddPlateCliJson {
    pub(super) fixture_id: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct PlateFlipWizardCliJson {
    pub(super) preset: FixturePlatePreset,
    pub(super) grid_pitch_mm: f64,
    pub(super) pin_spacing_mm: f64,
    pub(super) pin_grid_coords: Vec<[i32; 2]>,
    pub(super) setup2_pin_grid_coords: Vec<[i32; 2]>,
    pub(super) clamp_grid_coords: Vec<[i32; 2]>,
    pub(super) max_flip_alignment_error_mm: f64,
    pub(super) probed_pin_wcs: bool,
    pub(super) emit_probe_macro: bool,
    #[serde(default)]
    pub(super) vise_prep_setup_idx: Option<usize>,
    pub(super) setup1_idx: usize,
    pub(super) setup2_idx: usize,
}

#[derive(Debug, Deserialize)]
pub(super) struct SketchExtractMisalignedCliJson {
    pub(super) aligned: bool,
    #[serde(default)]
    pub(super) cos_z: f64,
    #[serde(default)]
    pub(super) error_kind: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ProjectSetPropsCliJson {
    pub(super) presets_updated: usize,
}

pub(super) fn convert_sim_report(s: SetupSimReportCliJson) -> DriverSimResult {
    DriverSimResult {
        carried_over_from_setup: s.carried_over_from_setup,
        stock_kind: s.stock_kind,
        initial_stock_volume_mm3: s.initial_stock_volume_mm3,
        starting_stock_volume_mm3: s
            .starting_stock_volume_mm3
            .unwrap_or(s.initial_stock_volume_mm3),
        remaining_stock_volume_mm3: s.remaining_stock_volume_mm3,
        removed_volume_mm3: s.removed_volume_mm3,
        total_time_sec: s.total_time_sec,
        critical_error_count: s.critical_error_count,
        warning_count: s.warning_count,
        diagnostics: s.diagnostics,
        error_report: s.error_report,
        surface_finish_report: s.surface_finish_report,
        smooth_preview: s.smooth_preview.map(|sp| DriverSmoothPreviewSummary {
            raw_vertex_count: sp.raw_vertex_count,
            raw_triangle_count: sp.raw_triangle_count,
            raw_non_flat_quad_count: sp.raw_non_flat_quad_count,
            smoothed_vertex_count: sp.smoothed_vertex_count,
            smoothed_triangle_count: sp.smoothed_triangle_count,
            smoothed_non_flat_quad_count: sp.smoothed_non_flat_quad_count,
            volume_before_mm3: sp.volume_before_mm3,
            volume_after_mm3: sp.volume_after_mm3,
            volume_delta_mm3: sp.volume_delta_mm3,
            metrology_invariant: sp.metrology_invariant,
        }),
        ray_probes: s
            .ray_probes
            .into_iter()
            .map(|rp| DriverRayProbeResult {
                origin_wcs: rp.origin_wcs,
                dir_wcs: rp.dir_wcs,
                hit: rp.hit,
                span_count: rp.span_count,
                spans: rp
                    .spans
                    .into_iter()
                    .map(|sp| DriverRaySpan {
                        t_enter: sp.t_enter,
                        t_exit: sp.t_exit,
                        length_mm: sp.length_mm,
                        entry_wcs: sp.entry_wcs,
                        exit_wcs: sp.exit_wcs,
                    })
                    .collect(),
            })
            .collect(),
        tab_verification: s.tab_verification.map(|tv| DriverTabVerification {
            total_tabs: tv.total_tabs,
            intact_tabs: tv.intact_tabs,
            failed_tabs: tv.failed_tabs,
            passed: tv.passed,
            checks: tv
                .checks
                .into_iter()
                .map(|c| DriverTabCheck {
                    op_id: c.op_id,
                    op_name: c.op_name,
                    tab_index: c.tab_index,
                    expected_min_bridge_z_wcs: c.expected_min_bridge_z_wcs,
                    actual_bridge_z_wcs: c.actual_bridge_z_wcs,
                    adjacent_kerf_z_wcs: c.adjacent_kerf_z_wcs,
                    intact: c.intact,
                    detail: c.detail,
                })
                .collect(),
        }),
        rotary_zone_metrics: s.rotary_zone_metrics.map(|m| DriverRotaryZoneMetrics {
            sample_count: m.sample_count,
            rms_mm: m.rms_mm,
            signed_bias_mm: m.signed_bias_mm,
            max_gouge_mm: m.max_gouge_mm,
            in_tol_pct: m.in_tol_pct,
        }),
        full_result: None,
        backend_is_gpu: s.backend.is_gpu,
        exported_stock_stl_bytes: None,
    }
}

pub(super) fn measure_payload_to_result(payload: MeasurePayloadCliJson) -> MeasurementResult {
    let v3 = |a: [f64; 3]| DVec3::new(a[0], a[1], a[2]);
    match payload {
        MeasurePayloadCliJson::SingleCylinder {
            face_id,
            is_internal,
            diameter_mm,
            depth_mm,
            center_wcs,
            axis_wcs,
            top_z_wcs,
            bottom_z_wcs,
        } => {
            let anchor = v3(center_wcs);
            MeasurementResult::SingleEntity {
                target: MeasureSnapTarget::BRepCylindricalFace {
                    face_id: FaceId(face_id),
                    axis_origin_wcs: anchor,
                    axis_dir_wcs: v3(axis_wcs),
                    diameter_mm,
                    depth_mm,
                    is_internal,
                    top_z_wcs,
                    bottom_z_wcs,
                },
                anchor_wcs: anchor,
                primary_value_mm: Some(diameter_mm),
            }
        }
        MeasurePayloadCliJson::SinglePlane {
            face_id,
            point_wcs,
            normal_wcs,
            z_wcs,
            area_mm2,
        } => {
            let anchor = v3(point_wcs);
            MeasurementResult::SingleEntity {
                target: MeasureSnapTarget::BRepPlanarFace {
                    face_id: FaceId(face_id),
                    point_wcs: anchor,
                    normal_wcs: v3(normal_wcs),
                    z_wcs,
                    area_mm2,
                },
                anchor_wcs: anchor,
                primary_value_mm: Some(z_wcs),
            }
        }
        MeasurePayloadCliJson::SinglePoint { pos_wcs } => {
            let anchor = v3(pos_wcs);
            MeasurementResult::SingleEntity {
                target: MeasureSnapTarget::BRepVertex { pos_wcs: anchor },
                anchor_wcs: anchor,
                primary_value_mm: None,
            }
        }
        MeasurePayloadCliJson::ParallelPlanes {
            p1_wcs,
            p2_wcs,
            normal_wcs,
            perpendicular_gap_mm,
            distance_3d_mm,
            delta_z_wcs,
            is_horizontal,
        } => {
            let p1 = v3(p1_wcs);
            let p2 = v3(p2_wcs);
            MeasurementResult::ParallelPlanes {
                p1_wcs: p1,
                p2_wcs: p2,
                leader_p1_wcs: p1,
                leader_p2_wcs: p2,
                normal_wcs: v3(normal_wcs),
                perpendicular_gap_mm,
                distance_3d_mm,
                delta_z_wcs,
                is_horizontal,
            }
        }
        MeasurePayloadCliJson::AngledPlanes {
            p1_wcs,
            p2_wcs,
            normal1_wcs,
            normal2_wcs,
            acute_angle_deg,
            supplementary_angle_deg,
            intersection_dir_wcs,
        } => MeasurementResult::AngledPlanes {
            p1_wcs: v3(p1_wcs),
            p2_wcs: v3(p2_wcs),
            normal1_wcs: v3(normal1_wcs),
            normal2_wcs: v3(normal2_wcs),
            acute_angle_deg,
            supplementary_angle_deg,
            intersection_dir_wcs: v3(intersection_dir_wcs),
        },
        MeasurePayloadCliJson::CylinderToCylinder {
            c1_wcs,
            c2_wcs,
            diameter1_mm,
            diameter2_mm,
            center_distance_3d_mm,
            center_distance_xy_mm,
            perpendicular_pitch_mm,
            delta_wcs,
            min_wall_thickness_mm,
            parallel_axes,
        } => MeasurementResult::CylinderToCylinder {
            c1_wcs: v3(c1_wcs),
            c2_wcs: v3(c2_wcs),
            diameter1_mm,
            diameter2_mm,
            center_distance_3d_mm,
            center_distance_xy_mm,
            perpendicular_pitch_mm,
            delta_wcs: v3(delta_wcs),
            min_wall_thickness_mm,
            parallel_axes,
        },
        MeasurePayloadCliJson::PointToPlane {
            point_wcs,
            plane_point_wcs,
            plane_normal_wcs,
            signed_distance_mm,
            abs_distance_mm,
            delta_z_wcs,
        } => {
            let p = v3(point_wcs);
            let n = v3(plane_normal_wcs);
            MeasurementResult::PointToPlane {
                point_wcs: p,
                plane_point_wcs: v3(plane_point_wcs),
                plane_normal_wcs: n,
                projected_on_plane_wcs: p - n * signed_distance_mm,
                signed_distance_mm,
                abs_distance_mm,
                delta_z_wcs,
            }
        }
        MeasurePayloadCliJson::PointToPoint {
            p1_wcs,
            p2_wcs,
            distance_3d_mm,
            distance_xy_mm,
            delta_wcs,
        } => MeasurementResult::PointToPoint {
            p1_wcs: v3(p1_wcs),
            p2_wcs: v3(p2_wcs),
            distance_3d_mm,
            delta_wcs: v3(delta_wcs),
            distance_xy_mm,
        },
    }
}

pub(super) fn parse_reach_issue_kind(s: &str) -> ReachIssueKind {
    match s {
        "narrow_slot_blocked" => ReachIssueKind::NarrowSlotBlocked,
        "exceeds_flute_length" => ReachIssueKind::ExceedsFluteLength,
        "exceeds_stickout" => ReachIssueKind::ExceedsStickout,
        _ => ReachIssueKind::TightCorner,
    }
}

pub(super) fn parse_reach_severity(s: &str) -> ReachSeverity {
    if s == "critical" {
        ReachSeverity::Critical
    } else {
        ReachSeverity::Warning
    }
}

pub(super) fn hershey_cli_name(font: HersheyFontKind) -> &'static str {
    match font {
        HersheyFontKind::SimplexSans => "hershey-simplex",
        HersheyFontKind::DuplexRoman => "hershey-duplex",
        HersheyFontKind::Mono => "hershey-mono",
        HersheyFontKind::Script => "hershey-script",
    }
}

pub(super) fn mesh_unit_cli_arg(unit: Option<MeshUnitKind>) -> &'static str {
    match unit {
        None => "auto",
        Some(MeshUnitKind::Millimeter) => "mm",
        Some(MeshUnitKind::Inch) => "in",
        Some(MeshUnitKind::Centimeter) => "cm",
        Some(MeshUnitKind::Meter) => "m",
        Some(MeshUnitKind::Foot) => "ft",
        Some(MeshUnitKind::Micron) => "um",
    }
}

pub(super) fn sim_engine_cli_arg(engine: SimEngineKind) -> &'static str {
    match engine {
        SimEngineKind::Heightmap => "heightmap",
        SimEngineKind::TriDexel => "tri-dexel",
    }
}

pub(super) fn sim_resolution_cli_arg(res: SimResolution) -> &'static str {
    match res {
        SimResolution::Standard => "standard",
        SimResolution::Fine => "fine",
        SimResolution::Ultra => "ultra",
    }
}

pub(super) fn vector_units_cli_arg(units: VectorImportUnits) -> &'static str {
    match units {
        VectorImportUnits::Millimeters => "mm",
        VectorImportUnits::Inches => "in",
        VectorImportUnits::Centimeters => "cm",
        VectorImportUnits::AutoDetect {
            fallback: chip_math::DisplayUnit::Inch,
        } => "auto_in",
        VectorImportUnits::AutoDetect { .. } => "auto",
    }
}

pub(super) fn plate_preset_cli_arg(preset: FixturePlatePreset) -> &'static str {
    match preset {
        FixturePlatePreset::SmwMetric20mm => "smw-20mm",
        FixturePlatePreset::SmwCarveraAir20mm => "smw-carvera-air-20mm",
        FixturePlatePreset::SmwImperialHalfInch => "smw-half-inch",
        FixturePlatePreset::SmwImperialOneInch => "smw-1in",
        FixturePlatePreset::SmwMicro10mm => "smw-10mm",
        FixturePlatePreset::Custom => "custom",
    }
}

pub(super) fn pin_z_datum_cli_arg(z: PinWcsZDatum) -> &'static str {
    match z {
        PinWcsZDatum::StockTop => "stock-top",
        PinWcsZDatum::PlateTop => "plate-top",
        PinWcsZDatum::PinTop => "pin-top",
        PinWcsZDatum::StockBottom => "stock-bottom",
    }
}

pub(super) fn parse_pin_centers_from_flip_jig_stdout(stdout: &str) -> Vec<DVec2> {
    let mut pins = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("Pin #") {
            continue;
        }
        let Some(x_pos) = trimmed.find("X=") else {
            continue;
        };
        let Some(y_pos) = trimmed.find("Y=") else {
            continue;
        };
        let x_part = &trimmed[x_pos + 2..];
        let x_str = x_part.split_whitespace().next().unwrap_or("");
        let y_part = &trimmed[y_pos + 2..];
        let y_str = y_part.split_whitespace().next().unwrap_or("");
        if let (Ok(x), Ok(y)) = (x_str.parse::<f64>(), y_str.parse::<f64>()) {
            pins.push(DVec2::new(x, y));
        }
    }
    pins
}

pub(super) fn parse_flip_jig_metrics_from_stdout(stdout: &str) -> (f64, f64) {
    let mut sym_err = 0.0_f64;
    let mut min_clear = 0.0_f64;
    for line in stdout.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Symmetry error:") {
            if let Some(num) = rest.split_whitespace().next()
                && let Ok(v) = num.parse::<f64>()
            {
                sym_err = v;
            }
            if let Some(idx) = rest.find("Min part clearance:") {
                let clear_part = &rest[idx + "Min part clearance:".len()..];
                if let Some(num) = clear_part.split_whitespace().next()
                    && let Ok(v) = num.parse::<f64>()
                {
                    min_clear = v;
                }
            }
        }
    }
    (sym_err, min_clear)
}

pub(super) fn parse_layers_from_inspect_stdout(stdout: &str) -> Vec<String> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Layers (")
            && let Some((_, rhs)) = trimmed.split_once("):")
        {
            return rhs
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    Vec::new()
}

pub(super) fn synthetic_json_error() -> FusionImportError {
    match serde_json::from_str::<serde_json::Value>("{") {
        Err(err) => FusionImportError::Json(err),
        Ok(_) => FusionImportError::MissingJsonInArchive,
    }
}

// ── Phase 54 CLI JSON Wrappers & Cached Sim Metadata ─────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
pub(super) struct CliCachedSimMeta {
    pub engine: chip_sim::SimEngineKind,
    pub resolution: chip_sim::SimResolution,
    pub backend: chip_sim::SimComputeBackendChoice,
    pub initial_stock_from_part: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct CliErrJson {
    #[serde(default)]
    pub error_code: String,
    #[serde(default)]
    pub error: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct CliCadInspectWrapper {
    pub cad_report: crate::driver::p54_types::CadModelInspectionReport,
}

#[derive(Debug, Deserialize)]
pub(super) struct CliMeasureReportWrapper {
    pub report: crate::driver::p54_types::CadMeasurementReport,
}

#[derive(Debug, Deserialize)]
pub(super) struct CliSetupInspectWrapper {
    pub inspection: Option<crate::driver::p54_types::SetupInspectionReport>,
}

#[derive(Debug, Deserialize)]
pub(super) struct CliSketchInspectWrapper {
    pub inspection: crate::driver::p54_types::SketchInspectionReport,
}

#[derive(Debug, Deserialize)]
pub(super) struct CliToolInspectWrapper {
    pub profile: crate::driver::p54_types::ToolProfileReport,
}

#[derive(Debug, Deserialize)]
pub(super) struct CliStockProbeWrapper {
    pub probe: crate::driver::p54_types::StockCaliperReport,
}

#[derive(Debug, Serialize)]
pub(super) struct ClBundleOpJson {
    pub setup_id: String,
    pub setup_name: String,
    pub op_id: String,
    pub op_name: String,
    pub op_kind: String,
    pub toolpath: chip_cam::GeneratedToolpath,
}

#[derive(Debug, Serialize)]
pub(super) struct ClBundleSetupJson {
    pub setup_id: String,
    pub setup_name: String,
    pub operation_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct ClBundleJson {
    pub schema_version: u32,
    pub project_name: String,
    pub setups: Vec<ClBundleSetupJson>,
    pub operations: std::collections::BTreeMap<String, ClBundleOpJson>,
}

pub(super) fn cli_setup_report_to_metrics(
    r: &SetupSimReportCliJson,
) -> crate::driver::p54_types::SimulationMetricsReport {
    let mut issue_counts = chip_sim::SimDiagnosticCounts::default();
    for d in &r.diagnostics {
        match d.severity {
            chip_sim::SimSeverity::CriticalError => issue_counts.critical_errors += 1,
            chip_sim::SimSeverity::Warning => issue_counts.warnings += 1,
        }
        issue_counts.total += 1;
    }
    issue_counts.critical_errors = issue_counts.critical_errors.max(r.critical_error_count);
    issue_counts.warnings = issue_counts.warnings.max(r.warning_count);
    issue_counts.total = issue_counts
        .total
        .max(r.critical_error_count + r.warning_count);
    crate::driver::p54_types::SimulationMetricsReport {
        setup_id: r.setup_id.clone(),
        setup_name: r.setup_name.clone(),
        engine: r.engine.unwrap_or(chip_sim::SimEngineKind::Heightmap),
        backend: chip_stock::ActiveSimBackendInfo {
            is_gpu: r.backend.is_gpu,
            adapter_name: r.backend.name.clone(),
            ..Default::default()
        },
        stock_kind: r.stock_kind.clone(),
        carried_over_from_setup: r.carried_over_from_setup.clone(),
        passed: r.critical_error_count == 0,
        initial_stock_volume_mm3: r.initial_stock_volume_mm3,
        starting_stock_volume_mm3: r
            .starting_stock_volume_mm3
            .unwrap_or(r.initial_stock_volume_mm3),
        remaining_stock_volume_mm3: r.remaining_stock_volume_mm3,
        removed_volume_mm3: r.removed_volume_mm3,
        total_time_sec: r.total_time_sec,
        cutting_time_sec: r.cutting_time_sec,
        rapid_time_sec: r.rapid_time_sec,
        dwell_time_sec: 0.0,
        tool_change_time_sec: r.tool_change_time_sec,
        total_distance_mm: 0.0,
        critical_error_count: r.critical_error_count,
        warning_count: r.warning_count,
        diagnostic_count: r.diagnostics.len(),
        issue_counts,
        diagnostics: r.diagnostics.clone(),
        error_report: r.error_report.clone(),
        surface_finish_report: r.surface_finish_report.clone(),
        multi_setup: None,
    }
}
