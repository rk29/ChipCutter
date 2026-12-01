//! [`CliDriver`] — real `chipcutter` CLI driver (`chip_cli::run_from_args`) over scoped temp
//! project workspaces on disk.
//!
//! Exercises the real `clap` argument parser, subcommand dispatcher, exit codes, JSON/text
//! stdout/stderr, and written `.chip.toml`/`.nc`/`.ngc`/`.stl`/`.chipz`/`.tools.toml` artifacts.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use chip_cad::{
    CadDocument, CadError, FaceId, MeasureSnapTarget, MeasurementResult, MeshImportOptions,
    MeshUnitKind, ModelTransform, load_mesh_bytes, load_model_entry_cad_doc,
};
use chip_cam::{
    CamError, FixturePlatePreset, GeneratedToolpath, GridCoord, Operation, OperationKind,
    OperationStatus, PinWcsZDatum, ProbedPinDatumSummary, ReachAnalysisResult, ReachHighlightFace,
    ReachIssueKind, ReachSeverity, ResolvedRotaryConfig, ResolvedSetup, ResolvedStockGeometry,
    RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, StockAxis,
};
use chip_cli::CliRunOutput;
use chip_machines::{
    CARVERA_MACHINE_ID, MachineDefinition, builtin_carvera_machine, export_machine_to_path,
};
use chip_math::{Aabb3, ArcPolyline2D, DVec2, DVec3, MM_PER_INCH, RigidFrame3};
use chip_post::{PostError, PostOutputFile, PostProfile};
use chip_project::{
    CadReloadReport, FixturePlateWorkflowConfig, FlipAxis, FlipJigConfig, FlipJigPinCount,
    ModelEntry, OperationReloadOutcome, ProjectDocument, ProjectMachinabilityReport,
    ProjectValidationReport, SoftJawBoltPattern, SoftJawConfig, TempExtractGuard, ToolpathCache,
    ValidationDiagnostic, compute_operation_input_hash, compute_sha256_hex,
    create_private_temp_extract_dir, load_primary_cad_for_project,
};
use chip_sim::{SimDiagnostic, SimEngineKind, SimResolution};
use chip_sketch::{
    DxfImportReport, HersheyFontKind, SketchFontSource, SketchTextSpec, SvgImportReport,
    TextHAlign, TextVAlign, VectorImportUnits,
};
use chip_stock::StockErrorReport;
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, ChipThinningHint, CuttingPreset, FusionImportError,
    FusionImportReport, ProjectMaterialSelection, Tool, ToolLibrary,
};
use serde::{Deserialize, Serialize};

use crate::{
    driver::{
        BddDriver, DriverAdvisorFixOutcome, DriverBundleRoundtripOutcome, DriverFeedsCalcRequest,
        DriverFeedsCalcResult, DriverFixturePlateRequest, DriverFixturePlateSummary,
        DriverFlipJigOutcome, DriverGenerateOutcome, DriverGenerateRequest, DriverKind,
        DriverMachineGuardOutcome, DriverMaterialWorkflowOutcome, DriverParametricSketchSpec,
        DriverPlateFlipOutcome, DriverPostGuardOutcome, DriverPostRequest, DriverProbedPinDatum,
        DriverProjectOpenOutcome, DriverRayProbeResult, DriverRaySpan, DriverReloadOutcome,
        DriverSimResult, DriverSimSetupRequest, DriverSmoothPreviewSummary, DriverSoftJawOutcome,
        DriverTabCheck, DriverTabVerification, DriverUnsafeBundleError,
        in_process::build_fixture_plate_summary, not_applicable, unsupported,
    },
    registry::StepError,
};

/// Real CLI driver invoking `chip_cli::run_from_args` inside isolated temporary workspaces.
#[derive(Debug, Default)]
pub struct CliDriver {
    temp_guards: Vec<TempExtractGuard>,
}

impl CliDriver {
    /// Creates a new `CliDriver` with an empty set of scoped temp directories.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn alloc_workspace(&mut self, prefix: &str) -> Result<PathBuf, StepError> {
        let dir = create_private_temp_extract_dir(prefix)
            .map_err(|e| StepError::Execution(format!("create CLI workspace '{prefix}': {e}")))?;
        self.temp_guards.push(TempExtractGuard::new(dir.clone()));
        Ok(dir)
    }

    fn run_cli(args: &[String]) -> CliRunOutput {
        chip_cli::run_from_args(args.iter().map(String::as_str))
    }

    fn write_file(path: &Path, bytes: &[u8]) -> Result<(), StepError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| {
                StepError::Execution(format!("create dir '{}': {e}", parent.display()))
            })?;
        }
        fs::write(path, bytes)
            .map_err(|e| StepError::Execution(format!("write '{}': {e}", path.display())))
    }

    fn write_project_and_optional_model(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(PathBuf, PathBuf), StepError> {
        let dir = self.alloc_workspace(prefix)?;
        if let Some((model_name, bytes)) = model_bytes {
            let model_rel = project
                .primary_part_model()
                .map(|m| m.path.as_str())
                .unwrap_or(model_name);
            let model_path = dir.join(model_rel);
            Self::write_file(&model_path, bytes)?;
        }
        let proj_path = dir.join("job.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save temp CLI project: {e}")))?;
        Ok((dir, proj_path))
    }
}

#[derive(Debug, Deserialize)]
struct ValidateReportCliJson {
    passed: bool,
    diagnostics: Vec<ValidationDiagnostic>,
    #[serde(default)]
    physics: Option<ProjectMachinabilityReport>,
}

#[derive(Debug, Deserialize)]
struct SmoothPreviewCliJson {
    raw_vertex_count: usize,
    raw_triangle_count: usize,
    raw_non_flat_quad_count: usize,
    smoothed_vertex_count: usize,
    smoothed_triangle_count: usize,
    smoothed_non_flat_quad_count: usize,
    volume_before_mm3: f64,
    volume_after_mm3: f64,
    volume_delta_mm3: f64,
    metrology_invariant: bool,
}

#[derive(Debug, Deserialize)]
struct RaySpanCliJson {
    t_enter: f64,
    t_exit: f64,
    length_mm: f64,
    entry_wcs: [f64; 3],
    exit_wcs: [f64; 3],
}

#[derive(Debug, Deserialize)]
struct RayProbeResultCliJson {
    origin_wcs: [f64; 3],
    dir_wcs: [f64; 3],
    hit: bool,
    span_count: usize,
    #[serde(default)]
    spans: Vec<RaySpanCliJson>,
}

#[derive(Debug, Deserialize)]
struct TabCheckCliJson {
    op_id: String,
    op_name: String,
    tab_index: usize,
    expected_min_bridge_z_wcs: f64,
    actual_bridge_z_wcs: f64,
    adjacent_kerf_z_wcs: f64,
    intact: bool,
    #[serde(default)]
    detail: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TabVerificationCliJson {
    total_tabs: usize,
    intact_tabs: usize,
    failed_tabs: usize,
    passed: bool,
    #[serde(default)]
    checks: Vec<TabCheckCliJson>,
}

#[derive(Debug, Deserialize)]
struct RotaryZoneMetricsCliJson {
    sample_count: usize,
    rms_mm: f64,
    signed_bias_mm: f64,
    max_gouge_mm: f64,
    in_tol_pct: f64,
}

#[derive(Debug, Deserialize)]
struct SetupSimReportCliJson {
    #[serde(default)]
    carried_over_from_setup: Option<String>,
    #[serde(default)]
    stock_kind: String,
    initial_stock_volume_mm3: f64,
    #[serde(default)]
    starting_stock_volume_mm3: Option<f64>,
    remaining_stock_volume_mm3: f64,
    removed_volume_mm3: f64,
    critical_error_count: usize,
    warning_count: usize,
    #[serde(default)]
    diagnostics: Vec<SimDiagnostic>,
    #[serde(default)]
    error_report: Option<StockErrorReport>,
    #[serde(default)]
    smooth_preview: Option<SmoothPreviewCliJson>,
    #[serde(default)]
    ray_probes: Vec<RayProbeResultCliJson>,
    #[serde(default)]
    tab_verification: Option<TabVerificationCliJson>,
    #[serde(default)]
    rotary_zone_metrics: Option<RotaryZoneMetricsCliJson>,
}

#[derive(Debug, Deserialize)]
struct GenerateErrorCliJson {
    scope: String,
    message: String,
}

#[derive(Debug, Deserialize)]
struct GenerateReportCliJson {
    passed: bool,
    #[serde(default)]
    errors: Vec<GenerateErrorCliJson>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ClExportSetupCliJson {
    setup_id: String,
    setup_name: String,
    operation_ids: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ClExportOperationCliJson {
    setup_id: String,
    setup_name: String,
    op_id: String,
    op_name: String,
    op_kind: String,
    toolpath: GeneratedToolpath,
}

#[derive(Debug, Serialize, Deserialize)]
struct ClExportBundleCliJson {
    schema_version: u32,
    project_name: String,
    setups: Vec<ClExportSetupCliJson>,
    operations: BTreeMap<String, ClExportOperationCliJson>,
}

#[derive(Debug, Deserialize)]
struct OpEditCliJson {
    #[serde(default)]
    invalidated_op_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum MeasurePayloadCliJson {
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
struct MeasureReportCliJson {
    measurement: MeasurePayloadCliJson,
}

#[derive(Debug, Deserialize)]
struct ReachFaceIssueCliJson {
    face_id: Option<u32>,
    kind: String,
    severity: String,
    measured_value_mm: f64,
    limit_value_mm: f64,
    detail: String,
}

#[derive(Debug, Deserialize)]
struct ReachReportCliJson {
    tool_name: String,
    tool_diameter_mm: f64,
    tool_flute_length_mm: f64,
    tool_effective_reach_mm: f64,
    tool_stickout_length_mm: f64,
    #[serde(default)]
    min_internal_radius_mm: Option<f64>,
    has_sharp_internal_corners: bool,
    max_feature_depth_mm: f64,
    amber_count: usize,
    crimson_count: usize,
    tight_corner_count: usize,
    narrow_slot_count: usize,
    flute_exceeded_count: usize,
    stickout_exceeded_count: usize,
    #[serde(default)]
    face_issues: Vec<ReachFaceIssueCliJson>,
}

#[derive(Debug, Deserialize)]
struct AdvisorFixReportCliJson {
    applied_count: usize,
    after_report: ProjectMachinabilityReport,
}

#[derive(Debug, Deserialize)]
struct RadialThinningCliJson {
    thinning_active: bool,
    thickness_ratio: f64,
    actual_hex_mm: f64,
    compensated_feed_mm_min: f64,
    uncapped_hint_feed_mm_min: f64,
}

#[derive(Debug, Deserialize)]
struct ToolsCalcCliJson {
    surface_speed_m_min: f64,
    spindle_rpm: f64,
    chipload_mm_tooth: f64,
    cutting_feed_mm_min: f64,
    lead_feed_mm_min: f64,
    ramp_feed_mm_min: f64,
    plunge_feed_mm_min: f64,
    #[serde(default)]
    radial_thinning: Option<RadialThinningCliJson>,
}

#[derive(Debug, Deserialize)]
struct MatchPresetCliJson {
    #[serde(default)]
    matched_preset: Option<CuttingPreset>,
}

#[derive(Debug, Deserialize)]
struct PostProfileCliJson {
    is_builtin: bool,
    #[serde(flatten)]
    profile: PostProfile,
}

#[derive(Debug, Deserialize)]
struct MachineCliJson {
    is_builtin: bool,
    #[serde(flatten)]
    machine: MachineDefinition,
}

#[derive(Debug, Deserialize)]
struct AabbCliJson {
    min: [f64; 3],
    max: [f64; 3],
}

#[derive(Debug, Deserialize)]
struct FrameCliJson {
    origin_world_mm: [f64; 3],
    x_axis: [f64; 3],
    y_axis: [f64; 3],
    z_axis: [f64; 3],
}

#[derive(Debug, Deserialize)]
struct RotaryEnvelopeCliJson {
    mode: RotaryDriveMode,
    axis: RotaryAxisKind,
    direction: RotaryDirection,
    axis_letter: char,
    center_wcs: [f64; 3],
    stock_u_min_mm: f64,
    stock_u_max_mm: f64,
    stock_outer_radius_mm: f64,
    clearance_radius_mm: f64,
    chuck_end_positive: bool,
    chuck_u_min_mm: f64,
    chuck_u_max_mm: f64,
    chuck_radius_mm: f64,
    unwind_mode: RotaryUnwindMode,
}

#[derive(Debug, Deserialize)]
struct StockCylinderCliJson {
    axis: StockAxis,
    center_wcs: [f64; 3],
    radius_mm: f64,
    min_axial_mm: f64,
    max_axial_mm: f64,
}

#[derive(Debug, Deserialize)]
struct SetupInspectCliJson {
    wcs_frame: FrameCliJson,
    stock_aabb_wcs: AabbCliJson,
    #[serde(default)]
    stock_cylinder: Option<StockCylinderCliJson>,
    model_aabb_wcs: AabbCliJson,
    clearance_z_wcs: f64,
    retract_z_wcs: f64,
    #[serde(default)]
    rotary_envelope: Option<RotaryEnvelopeCliJson>,
    #[serde(default)]
    probed_pin_datum: Option<ProbedPinDatumSummary>,
}

#[derive(Debug, Deserialize)]
struct AddPlateCliJson {
    fixture_id: String,
}

#[derive(Debug, Deserialize)]
struct PlateFlipWizardCliJson {
    preset: FixturePlatePreset,
    grid_pitch_mm: f64,
    pin_spacing_mm: f64,
    pin_grid_coords: Vec<[i32; 2]>,
    setup2_pin_grid_coords: Vec<[i32; 2]>,
    clamp_grid_coords: Vec<[i32; 2]>,
    max_flip_alignment_error_mm: f64,
    probed_pin_wcs: bool,
    emit_probe_macro: bool,
    #[serde(default)]
    vise_prep_setup_idx: Option<usize>,
    setup1_idx: usize,
    setup2_idx: usize,
}

#[derive(Debug, Deserialize)]
struct SketchExtractMisalignedCliJson {
    aligned: bool,
    #[serde(default)]
    cos_z: f64,
    #[serde(default)]
    error_kind: String,
}

#[derive(Debug, Deserialize)]
struct ProjectSetPropsCliJson {
    presets_updated: usize,
}

fn convert_sim_report(s: SetupSimReportCliJson) -> DriverSimResult {
    DriverSimResult {
        carried_over_from_setup: s.carried_over_from_setup,
        stock_kind: s.stock_kind,
        initial_stock_volume_mm3: s.initial_stock_volume_mm3,
        starting_stock_volume_mm3: s
            .starting_stock_volume_mm3
            .unwrap_or(s.initial_stock_volume_mm3),
        remaining_stock_volume_mm3: s.remaining_stock_volume_mm3,
        removed_volume_mm3: s.removed_volume_mm3,
        critical_error_count: s.critical_error_count,
        warning_count: s.warning_count,
        diagnostics: s.diagnostics,
        error_report: s.error_report,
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
        rotary_zone_metrics: s
            .rotary_zone_metrics
            .map(|m| super::DriverRotaryZoneMetrics {
                sample_count: m.sample_count,
                rms_mm: m.rms_mm,
                signed_bias_mm: m.signed_bias_mm,
                max_gouge_mm: m.max_gouge_mm,
                in_tol_pct: m.in_tol_pct,
            }),
        full_result: None,
    }
}

fn measure_payload_to_result(payload: MeasurePayloadCliJson) -> MeasurementResult {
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

fn parse_reach_issue_kind(s: &str) -> ReachIssueKind {
    match s {
        "narrow_slot_blocked" => ReachIssueKind::NarrowSlotBlocked,
        "exceeds_flute_length" => ReachIssueKind::ExceedsFluteLength,
        "exceeds_stickout" => ReachIssueKind::ExceedsStickout,
        _ => ReachIssueKind::TightCorner,
    }
}

fn parse_reach_severity(s: &str) -> ReachSeverity {
    if s == "critical" {
        ReachSeverity::Critical
    } else {
        ReachSeverity::Warning
    }
}

fn hershey_cli_name(font: HersheyFontKind) -> &'static str {
    match font {
        HersheyFontKind::SimplexSans => "hershey-simplex",
        HersheyFontKind::DuplexRoman => "hershey-duplex",
        HersheyFontKind::Mono => "hershey-mono",
        HersheyFontKind::Script => "hershey-script",
    }
}

#[derive(Debug, Deserialize)]
struct ProjectSimReportCliJson {
    passed: bool,
    setups: Vec<SetupSimReportCliJson>,
    #[serde(default)]
    cumulative_error_report: Option<StockErrorReport>,
}

#[derive(Debug, Deserialize)]
struct BuildFileSummaryCliJson {
    filename: String,
    line_count: usize,
    max_line_chars: usize,
    tool_numbers: Vec<u32>,
    operation_names: Vec<String>,
    est_time_sec: f64,
    #[serde(default)]
    warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct BuildSummaryCliJson {
    files: Vec<BuildFileSummaryCliJson>,
}

fn mesh_unit_cli_arg(unit: Option<MeshUnitKind>) -> &'static str {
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

fn sim_engine_cli_arg(engine: SimEngineKind) -> &'static str {
    match engine {
        SimEngineKind::Heightmap => "heightmap",
        SimEngineKind::TriDexel => "tri-dexel",
    }
}

fn sim_resolution_cli_arg(res: SimResolution) -> &'static str {
    match res {
        SimResolution::Standard => "standard",
        SimResolution::Fine => "fine",
        SimResolution::Ultra => "ultra",
    }
}

fn vector_units_cli_arg(units: VectorImportUnits) -> &'static str {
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

fn parse_pin_centers_from_flip_jig_stdout(stdout: &str) -> Vec<DVec2> {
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

fn parse_flip_jig_metrics_from_stdout(stdout: &str) -> (f64, f64) {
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

fn parse_layers_from_inspect_stdout(stdout: &str) -> Vec<String> {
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

fn synthetic_json_error() -> FusionImportError {
    match serde_json::from_str::<serde_json::Value>("{") {
        Err(err) => FusionImportError::Json(err),
        Ok(_) => FusionImportError::MissingJsonInArchive,
    }
}

impl BddDriver for CliDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Cli
    }

    fn require_gui(&mut self, action: &str) -> Result<(), StepError> {
        Err(not_applicable(DriverKind::Cli, action))
    }

    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Cli, action))
    }

    fn import_step(
        &mut self,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        let dir = self.alloc_workspace("bdd_cli_step_inspect")?;
        let step_path = dir.join(file_name);
        Self::write_file(&step_path, step_bytes)?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            step_path.to_string_lossy().into_owned(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter inspect` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        if !out.stdout.contains("=== ChipCutter STEP Inspection ===")
            || !out.stdout.contains("Bounding Box:")
        {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` output missing STEP inspection headers:\n{}",
                out.stdout
            )));
        }
        load_model_entry_cad_doc(&step_path, None)
            .map_err(|e| StepError::Execution(format!("reload inspected STEP: {e}")))
    }

    fn attempt_import_step_file(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            path.to_string_lossy().into_owned(),
        ]);
        if out.success() {
            let doc = load_model_entry_cad_doc(path, None)
                .map_err(|e| StepError::Execution(format!("load inspected STEP: {e}")))?;
            return Ok(Ok(doc));
        }
        let err_text = if out.stderr.trim().is_empty() {
            out.stdout.trim().to_string()
        } else {
            out.stderr.trim().to_string()
        };
        let lower = err_text.to_ascii_lowercase();
        let mapped = if lower.contains("empty") {
            CadError::EmptyInput
        } else if lower.contains("no geometry") || lower.contains("no solid") {
            CadError::NoGeometry
        } else {
            CadError::StepParse(err_text)
        };
        Ok(Err(mapped))
    }

    fn reload_step(
        &mut self,
        project: &mut ProjectDocument,
        v1_file_name: &str,
        v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_reload_step")?;
        let v1_path = dir.join(v1_file_name);
        let v2_path = dir.join(v2_file_name);
        let proj_v1_path = dir.join("job_v1.chip.toml");
        let proj_v2_path = dir.join("job_v2.chip.toml");

        Self::write_file(&v1_path, v1_step_bytes)?;
        Self::write_file(&v2_path, v2_step_bytes)?;
        project
            .save_to_path(&proj_v1_path)
            .map_err(|e| StepError::Execution(format!("save v1 project for CLI reload: {e}")))?;

        // 1. Always execute strict `chipcutter reload-step` (without `--allow-needs-repick`) first.
        let strict_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "reload-step".to_string(),
            proj_v1_path.to_string_lossy().into_owned(),
            "--step".to_string(),
            v2_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            proj_v2_path.to_string_lossy().into_owned(),
        ]);

        let effective_stdout = if expect_needs_repick {
            if strict_out.success() {
                return Err(StepError::Assertion(format!(
                    "`chipcutter reload-step` without `--allow-needs-repick` must exit non-zero when a bound feature is removed:\nstdout:\n{}",
                    strict_out.stdout
                )));
            }
            // 2. Re-run with `--allow-needs-repick` and verify exit 0 + `[REPICK! ]` output.
            let allow_out = Self::run_cli(&[
                "chipcutter".to_string(),
                "reload-step".to_string(),
                proj_v1_path.to_string_lossy().into_owned(),
                "--step".to_string(),
                v2_path.to_string_lossy().into_owned(),
                "-o".to_string(),
                proj_v2_path.to_string_lossy().into_owned(),
                "--allow-needs-repick".to_string(),
            ]);
            if !allow_out.success() {
                return Err(StepError::Execution(format!(
                    "`chipcutter reload-step --allow-needs-repick` failed (exit {}):\nstdout: {}\nstderr: {}",
                    allow_out.exit_code, allow_out.stdout, allow_out.stderr
                )));
            }
            allow_out.stdout
        } else {
            if !strict_out.success() {
                return Err(StepError::Execution(format!(
                    "`chipcutter reload-step` failed unexpectedly (exit {}):\nstdout: {}\nstderr: {}",
                    strict_out.exit_code, strict_out.stdout, strict_out.stderr
                )));
            }
            strict_out.stdout
        };

        let mut reloaded_proj = ProjectDocument::load_from_path(&proj_v2_path)
            .map_err(|e| StepError::Execution(format!("reload updated project from disk: {e}")))?;

        // Reconstruct `CadReloadReport` and transient `OperationStatus` directly from CLI stdout lines!
        let mut report = CadReloadReport::default();
        for line in effective_stdout.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("[REBOUND ]") {
                let rest = rest.trim();
                let (setup_name, op_part) = rest.split_once("->").unwrap_or(("", rest));
                let setup_name = setup_name.trim().to_string();
                let op_name = op_part
                    .split('(')
                    .next()
                    .unwrap_or(op_part)
                    .trim()
                    .to_string();
                let op_id = reloaded_proj
                    .setups
                    .iter()
                    .flat_map(|s| s.operations.iter())
                    .find(|o| o.name == op_name)
                    .map(|o| o.id.clone())
                    .unwrap_or_default();
                report.rebound_dirty_count += 1;
                report
                    .operation_outcomes
                    .push(OperationReloadOutcome::ReboundDirty {
                        setup_name,
                        op_id,
                        op_name,
                        updated_indices: 1,
                    });
            } else if let Some(rest) = trimmed.strip_prefix("[REPICK! ]") {
                let rest = rest.trim();
                let (setup_name, op_and_reason) = rest.split_once("->").unwrap_or(("", rest));
                let setup_name = setup_name.trim().to_string();
                let (op_name_raw, reason_raw) = op_and_reason
                    .split_once(':')
                    .unwrap_or((op_and_reason, "feature missing"));
                let op_name = op_name_raw.trim().to_string();
                let reason = reason_raw.trim().to_string();
                let mut found_id = String::new();
                for s in &mut reloaded_proj.setups {
                    for o in &mut s.operations {
                        if o.name == op_name {
                            found_id = o.id.clone();
                            o.runtime_status = OperationStatus::NeedsRepick {
                                message: reason.clone(),
                            };
                        }
                    }
                }
                report.needs_repick_count += 1;
                report
                    .operation_outcomes
                    .push(OperationReloadOutcome::NeedsRepick {
                        setup_name,
                        op_id: found_id,
                        op_name,
                        reason,
                    });
            }
        }

        let doc_v2 = load_model_entry_cad_doc(&v2_path, None)
            .map_err(|e| StepError::Execution(format!("load Rev 2 STEP after CLI reload: {e}")))?;

        *project = reloaded_proj;
        Ok(DriverReloadOutcome {
            cad_doc: doc_v2,
            report,
        })
    }

    fn import_mesh(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_mesh_import")?;
        let mesh_path = dir.join(file_name);
        let proj_path = dir.join("mesh_job.chip.toml");
        Self::write_file(&mesh_path, bytes)?;

        let unit_arg = mesh_unit_cli_arg(unit_override);
        let imp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "import-mesh".to_string(),
            mesh_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--mesh-units".to_string(),
            unit_arg.to_string(),
        ]);

        if !imp_out.success() {
            let msg = if imp_out.stderr.trim().is_empty() {
                imp_out.stdout.trim().to_string()
            } else {
                imp_out.stderr.trim().to_string()
            };
            let lower = msg.to_ascii_lowercase();
            let err = if lower.contains("unsafe")
                || lower.contains("traversal")
                || lower.contains("escape")
                || lower.contains("..")
            {
                CadError::UnsafeArchivePath { entry_path: msg }
            } else if lower.contains("empty") {
                CadError::EmptyInput
            } else if lower.contains("no geometry") || lower.contains("no triangles") {
                CadError::NoGeometry
            } else {
                CadError::MeshParse {
                    format: "mesh",
                    detail: msg,
                }
            };
            return Ok(Err(err));
        }

        // Also exercise `chipcutter inspect` and `chipcutter validate` on the imported mesh project!
        let insp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            mesh_path.to_string_lossy().into_owned(),
            "--mesh-units".to_string(),
            unit_arg.to_string(),
        ]);
        if !insp_out.success()
            || !insp_out
                .stdout
                .contains("=== ChipCutter 3D Mesh Inspection ===")
        {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` failed on imported mesh (exit {}):\nstdout: {}\nstderr: {}",
                insp_out.exit_code, insp_out.stdout, insp_out.stderr
            )));
        }

        let val_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
        ]);
        if !val_out.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate` failed on imported mesh project (exit {}):\nstdout: {}\nstderr: {}",
                val_out.exit_code, val_out.stdout, val_out.stderr
            )));
        }

        let proj = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload mesh project: {e}")))?;
        if proj.schema_version != ProjectDocument::CURRENT_SCHEMA_VERSION {
            return Err(StepError::Assertion(format!(
                "import-mesh wrote schema_version {}, expected {}",
                proj.schema_version,
                ProjectDocument::CURRENT_SCHEMA_VERSION
            )));
        }
        let doc = load_primary_cad_for_project(&proj, Some(&dir)).map_err(|e| {
            StepError::Execution(format!("load primary CAD from mesh project: {e}"))
        })?;
        Ok(Ok(doc))
    }

    fn transform_model(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_transform_model")?;
        let raw_bytes = fs::read(model_path).map_err(|e| {
            StepError::Execution(format!("read source model '{}': {e}", model_path.display()))
        })?;
        let sha = compute_sha256_hex(&raw_bytes);

        // Reference `model_path` directly by absolute path so we prove CLI never mutates source on disk.
        let mut proj = ProjectDocument::new("CLI Transform Model Job");
        proj.models.push(ModelEntry::new(
            "model_1",
            model_path.to_string_lossy().into_owned(),
            &sha,
        ));
        let proj_path = dir.join("transform_job.chip.toml");
        proj.save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save transform job: {e}")))?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "transform-model".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--rot-x".to_string(),
            format!("{}", xf.rotate_deg[0]),
            "--rot-y".to_string(),
            format!("{}", xf.rotate_deg[1]),
            "--rot-z".to_string(),
            format!("{}", xf.rotate_deg[2]),
            format!("--scale-x={}", xf.scale[0]),
            format!("--scale-y={}", xf.scale[1]),
            format!("--scale-z={}", xf.scale[2]),
            "--move-x".to_string(),
            format!("{}", xf.translate_mm[0]),
            "--move-y".to_string(),
            format!("{}", xf.translate_mm[1]),
            "--move-z".to_string(),
            format!("{}", xf.translate_mm[2]),
        ]);

        if !out.success() {
            let msg = if out.stderr.trim().is_empty() {
                out.stdout.trim().to_string()
            } else {
                out.stderr.trim().to_string()
            };
            return Ok(Err(CadError::InvalidTransform(msg)));
        }

        // Verify `chipcutter validate` passes on the transformed project
        let val_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
        ]);
        if !val_out.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate` failed on transformed project (exit {}):\nstdout: {}\nstderr: {}",
                val_out.exit_code, val_out.stdout, val_out.stderr
            )));
        }

        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload transformed project: {e}")))?;
        let doc = load_primary_cad_for_project(&reloaded, Some(&dir)).map_err(|e| {
            StepError::Execution(format!("load transformed primary CAD from project: {e}"))
        })?;

        // Also verify `transform-model --reset` resets cleanly to identity and omits `transform` from TOML
        let reset_path = dir.join("transform_reset.chip.toml");
        let rst_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "transform-model".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            reset_path.to_string_lossy().into_owned(),
            "--reset".to_string(),
        ]);
        if !rst_out.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter transform-model --reset` failed:\nstderr: {}",
                rst_out.stderr
            )));
        }
        let reset_proj = ProjectDocument::load_from_path(&reset_path)
            .map_err(|e| StepError::Execution(format!("reload reset project: {e}")))?;
        if reset_proj.models[0].transform != ModelTransform::IDENTITY {
            return Err(StepError::Assertion(format!(
                "transform-model --reset did not restore identity transform: {:?}",
                reset_proj.models[0].transform
            )));
        }
        let raw_reset_toml = fs::read_to_string(&reset_path)
            .map_err(|e| StepError::Execution(format!("read reset TOML: {e}")))?;
        if raw_reset_toml.contains("[models.transform]")
            || raw_reset_toml.contains("rotate_deg")
            || raw_reset_toml.contains("translate_mm")
        {
            return Err(StepError::Assertion(
                "identity transform should be omitted from TOML after `transform-model --reset`"
                    .to_string(),
            ));
        }

        Ok(Ok(doc))
    }

    fn import_dxf(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_import_dxf")?;
        let dxf_path = dir.join("input.dxf");
        let proj_path = dir.join("dxf_job.chip.toml");
        Self::write_file(&dxf_path, dxf_bytes)?;

        let imp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "import-2d".to_string(),
            dxf_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--units".to_string(),
            vector_units_cli_arg(units).to_string(),
            "--join-tol".to_string(),
            format!("{join_tol_mm}"),
        ]);
        if !imp_out.success() {
            let msg = if imp_out.stderr.trim().is_empty() {
                imp_out.stdout.trim().to_string()
            } else {
                imp_out.stderr.trim().to_string()
            };
            return Ok(Err(msg));
        }

        let insp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            dxf_path.to_string_lossy().into_owned(),
            "--join-tol".to_string(),
            format!("{join_tol_mm}"),
        ]);
        if !insp_out.success() || !insp_out.stdout.contains("AutoCAD DXF") {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` failed on DXF (exit {}):\nstdout: {}\nstderr: {}",
                insp_out.exit_code, insp_out.stdout, insp_out.stderr
            )));
        }

        let proj = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload imported DXF project: {e}")))?;
        let sketch = proj.sketches.into_iter().next().ok_or_else(|| {
            StepError::Assertion("`chipcutter import-2d` wrote 0 sketches for DXF".to_string())
        })?;
        let available_layers = parse_layers_from_inspect_stdout(&insp_out.stdout);
        let unit_scale_to_mm = match units {
            VectorImportUnits::Inches => MM_PER_INCH,
            VectorImportUnits::Centimeters => 10.0,
            _ => 1.0,
        };
        Ok(Ok(DxfImportReport {
            sketch,
            detected_dxf_units: vector_units_cli_arg(units).to_string(),
            unit_scale_to_mm,
            available_layers,
        }))
    }

    fn import_svg(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_import_svg")?;
        let svg_path = dir.join("input.svg");
        let proj_path = dir.join("svg_job.chip.toml");
        Self::write_file(&svg_path, svg_bytes)?;

        let imp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "import-2d".to_string(),
            svg_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--svg-dpi".to_string(),
            format!("{dpi}"),
        ]);
        if !imp_out.success() {
            let msg = if imp_out.stderr.trim().is_empty() {
                imp_out.stdout.trim().to_string()
            } else {
                imp_out.stderr.trim().to_string()
            };
            return Ok(Err(msg));
        }

        let insp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "inspect".to_string(),
            svg_path.to_string_lossy().into_owned(),
            "--svg-dpi".to_string(),
            format!("{dpi}"),
        ]);
        if !insp_out.success() || !insp_out.stdout.contains("W3C SVG") {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect` failed on SVG (exit {}):\nstdout: {}\nstderr: {}",
                insp_out.exit_code, insp_out.stdout, insp_out.stderr
            )));
        }
        let dpi_tag = format!("{dpi:.0} DPI");
        if !insp_out.stdout.contains(&dpi_tag) {
            return Err(StepError::Assertion(format!(
                "`chipcutter inspect --svg-dpi {dpi}` output missing '{dpi_tag}':\n{}",
                insp_out.stdout
            )));
        }

        let proj = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload imported SVG project: {e}")))?;
        let sketch = proj.sketches.into_iter().next().ok_or_else(|| {
            StepError::Assertion("`chipcutter import-2d` wrote 0 sketches for SVG".to_string())
        })?;

        // Read the SVG viewBox/width/height scaled by `25.4 / dpi` for canvas_size_mm consistency
        let canvas_size_mm = extract_svg_canvas_mm(svg_bytes, dpi).unwrap_or_else(|| {
            let b = sketch.exact_aabb();
            DVec2::new(b.max.x, b.max.y)
        });

        Ok(Ok(SvgImportReport {
            sketch,
            scale_description: dpi_tag,
            canvas_size_mm,
        }))
    }

    fn add_workholding_fixtures(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        let Some((model_name, model_bytes)) = part_step_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "add_workholding_fixtures (missing model bytes on disk)",
            ));
        };

        // Add the fixture-role model entry & imported model fixture alongside CLI-added vise/clamp/spoilboard
        let dir = self.alloc_workspace("bdd_cli_workholding")?;
        let part_rel = project
            .primary_part_model()
            .map(|m| m.path.clone())
            .unwrap_or_else(|| model_name.to_string());
        Self::write_file(&dir.join(&part_rel), model_bytes)?;

        // Write a real STEP file for the fixture-role model so `chipcutter validate` & `workholding list` pass cleanly!
        let fix_sha = compute_sha256_hex(model_bytes);
        Self::write_file(&dir.join("tombstone_fixture.step"), model_bytes)?;
        project.models.push(ModelEntry::new_fixture(
            fixture_model_id,
            "tombstone_fixture.step",
            &fix_sha,
        ));
        project.setups[0]
            .fixtures
            .push(chip_cam::FixtureBody::default_imported_model(
                "fix_imported",
                "Imported Tombstone",
                fixture_model_id,
            ));

        let proj_path = dir.join("workholding.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save workholding project: {e}")))?;

        // 1. `chipcutter workholding add-vise`
        let vise_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "add-vise".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--name".to_string(),
            "Shop Vise".to_string(),
            "--axis".to_string(),
            "y".to_string(),
            "--jaw-width".to_string(),
            "120".to_string(),
            "--grip-depth".to_string(),
            "5".to_string(),
            "--parallels".to_string(),
        ]);
        if !vise_out.success() {
            return Err(StepError::Execution(format!(
                "`workholding add-vise` failed:\nstderr: {}",
                vise_out.stderr
            )));
        }

        // 2. `chipcutter workholding add-clamp`
        let clamp_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "add-clamp".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--name".to_string(),
            "Outer Toe Clamp".to_string(),
            "--x".to_string(),
            format!("{}", clamp_xy.x),
            "--y".to_string(),
            format!("{}", clamp_xy.y),
            "--yaw".to_string(),
            "0".to_string(),
        ]);
        if !clamp_out.success() {
            return Err(StepError::Execution(format!(
                "`workholding add-clamp` failed:\nstderr: {}",
                clamp_out.stderr
            )));
        }

        // 3. `chipcutter workholding add-spoilboard`
        let sb_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "add-spoilboard".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--name".to_string(),
            "Sacrificial Spoilboard".to_string(),
            "--thickness".to_string(),
            "18".to_string(),
            "--margin-xy".to_string(),
            "30".to_string(),
            "--allowed-overcut".to_string(),
            "0.5".to_string(),
        ]);
        if !sb_out.success() {
            return Err(StepError::Execution(format!(
                "`workholding add-spoilboard` failed:\nstderr: {}",
                sb_out.stderr
            )));
        }

        // 4. `chipcutter workholding list` — verify all 4 fixtures & WCS AABB appear in CLI output!
        let list_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "list".to_string(),
            proj_path.to_string_lossy().into_owned(),
        ]);
        if !list_out.success() {
            return Err(StepError::Execution(format!(
                "`workholding list` failed:\nstderr: {}",
                list_out.stderr
            )));
        }
        for needle in [
            "4 fixture(s)",
            "Shop Vise",
            "Outer Toe Clamp",
            "Sacrificial Spoilboard",
            "WCS AABB",
        ] {
            if !list_out.stdout.contains(needle) {
                return Err(StepError::Assertion(format!(
                    "`workholding list` stdout missing '{needle}':\n{}",
                    list_out.stdout
                )));
            }
        }

        // 5. `chipcutter validate --json`
        let val_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ]);
        let val_json: ValidateReportCliJson =
            serde_json::from_str(&val_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `validate --json` after workholding: {e}\nstdout: {}",
                    val_out.stdout
                ))
            })?;
        if val_out.success() != val_json.passed {
            return Err(StepError::Assertion(format!(
                "CLI validate exit code {} disagrees with JSON passed={}",
                val_out.exit_code, val_json.passed
            )));
        }

        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload workholding project: {e}")))?;
        *project = reloaded;
        Ok(ProjectValidationReport {
            diagnostics: val_json.diagnostics,
        })
    }

    fn run_flip_jig_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        let Some((model_name, bytes)) = part_step_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "run_flip_jig_wizard (missing model bytes)",
            ));
        };
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_flip_jig",
            project,
            Some((model_name, bytes)),
        )?;
        let out_proj_path = dir.join("with_flip_jig.chip.toml");

        let axis_str = match config.flip_axis {
            FlipAxis::XAxis => "x",
            FlipAxis::YAxis => "y",
        };
        let count_str = match config.pin_count {
            FlipJigPinCount::TwoOnAxis => "2",
            FlipJigPinCount::FourSymmetric => "4",
        };

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "flip-jig".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--axis".to_string(),
            axis_str.to_string(),
            "--pin-dia".to_string(),
            format!("{}", config.pin_diameter_mm),
            "--pin-clearance".to_string(),
            format!("{}", config.pin_fit_clearance_mm),
            "--count".to_string(),
            count_str.to_string(),
            "--poka-yoke".to_string(),
            format!("{}", config.poka_yoke_offset_mm),
            "--edge-margin".to_string(),
            format!("{}", config.edge_margin_mm),
            "-o".to_string(),
            out_proj_path.to_string_lossy().into_owned(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`workholding flip-jig` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }

        let reloaded = ProjectDocument::load_from_path(&out_proj_path)
            .map_err(|e| StepError::Execution(format!("reload flip-jig project: {e}")))?;
        let stdout_pin_centers = parse_pin_centers_from_flip_jig_stdout(&out.stdout);
        let (max_symmetry_error_mm, min_part_clearance_mm) =
            parse_flip_jig_metrics_from_stdout(&out.stdout);

        let setup2_flip =
            reloaded.setups.get(1).cloned().ok_or_else(|| {
                StepError::Assertion("flip-jig did not create Setup 2".to_string())
            })?;
        let pin_sketch = reloaded
            .sketches
            .iter()
            .find(|s| {
                s.name.to_ascii_lowercase().contains("pin")
                    || s.id.to_ascii_lowercase().contains("pin")
            })
            .or_else(|| reloaded.sketches.last());
        let pin_sketch_entity_count = pin_sketch.map_or(0, |s| s.entities.len());
        let sketch_pin_centers: Vec<DVec2> = pin_sketch
            .map(|s| {
                s.entities
                    .iter()
                    .filter_map(|e| e.entity.circle_center_mm())
                    .collect()
            })
            .unwrap_or_default();
        if !sketch_pin_centers.is_empty() && sketch_pin_centers.len() != stdout_pin_centers.len() {
            return Err(StepError::Assertion(format!(
                "flip-jig stdout pin count ({}) disagrees with saved sketch circles ({})",
                stdout_pin_centers.len(),
                sketch_pin_centers.len()
            )));
        }
        let pin_centers = if sketch_pin_centers.is_empty() {
            stdout_pin_centers
        } else {
            sketch_pin_centers
        };

        // Derive the realized flip centerline from the persisted pin circles' perpendicular midpoint
        // (matching `FlipJigPlan::flip_centerline_mm` to IEEE-754 precision; any asymmetry in the
        // pin set still fails both the CLI-reported `max_symmetry_error_mm` and pairwise mirroring).
        let flip_centerline_mm = if pin_centers.is_empty() {
            let resolved_s1 = reloaded.setups[0]
                .resolve_with_sketches(cad_doc, &reloaded.sketches, reloaded.display_units)
                .map_err(|e| {
                    StepError::Execution(format!("resolve setup 1 for centerline: {e}"))
                })?;
            let part_center = resolved_s1.model_aabb_wcs.center();
            match config.flip_axis {
                FlipAxis::XAxis => part_center.y,
                FlipAxis::YAxis => part_center.x,
            }
        } else {
            let mut v_min = f64::INFINITY;
            let mut v_max = f64::NEG_INFINITY;
            for pt in &pin_centers {
                let v = match config.flip_axis {
                    FlipAxis::XAxis => pt.y,
                    FlipAxis::YAxis => pt.x,
                };
                v_min = v_min.min(v);
                v_max = v_max.max(v);
            }
            0.5 * (v_min + v_max)
        };

        Ok(DriverFlipJigOutcome {
            plan: None,
            pin_centers_setup1_wcs: pin_centers,
            flip_axis: config.flip_axis,
            flip_centerline_mm,
            min_part_clearance_mm,
            max_symmetry_error_mm,
            pin_sketch_entity_count,
            setup2_flip,
        })
    }

    fn run_soft_jaw_wizard(
        &mut self,
        project: &ProjectDocument,
        _cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError> {
        let Some((model_name, bytes)) = part_step_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "run_soft_jaw_wizard (missing model bytes)",
            ));
        };
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_soft_jaws",
            project,
            Some((model_name, bytes)),
        )?;
        let out_proj_path = dir.join("with_soft_jaws.chip.toml");
        let stl_dir = dir.join("soft_jaw_stls");

        let axis_str = match config.clamp_axis {
            chip_cam::ViseClampAxis::Y => "y",
            chip_cam::ViseClampAxis::X => "x",
        };
        let bolt_str = match config.mounting_bolt_pattern {
            SoftJawBoltPattern::None => "none",
            SoftJawBoltPattern::Kurt6Inch => "kurt6",
            SoftJawBoltPattern::Milo4Inch => "milo4",
            SoftJawBoltPattern::CarveraModVise => "carvera",
            SoftJawBoltPattern::Custom { .. } => {
                return Err(unsupported(
                    DriverKind::Cli,
                    "run_soft_jaw_wizard (custom bolt pattern)",
                ));
            }
        };

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "soft-jaws".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--axis".to_string(),
            axis_str.to_string(),
            "--jaw-width".to_string(),
            format!("{}", config.jaw_width_mm),
            "--jaw-depth".to_string(),
            format!("{}", config.jaw_depth_mm),
            "--jaw-height".to_string(),
            format!("{}", config.jaw_height_mm),
            "--jaw-gap".to_string(),
            format!("{}", config.jaw_gap_mm),
            "--grip-depth".to_string(),
            format!("{}", config.grip_depth_mm),
            "--clearance".to_string(),
            format!("{}", config.part_clearance_mm),
            "--corner-relief".to_string(),
            format!("{}", config.corner_relief_radius_mm),
            "--bolt-pattern".to_string(),
            bolt_str.to_string(),
            "--add-setup".to_string(),
            "-o".to_string(),
            out_proj_path.to_string_lossy().into_owned(),
            "--export-stl-dir".to_string(),
            stl_dir.to_string_lossy().into_owned(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`workholding soft-jaws` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }

        let reloaded = ProjectDocument::load_from_path(&out_proj_path)
            .map_err(|e| StepError::Execution(format!("reload soft-jaws project: {e}")))?;
        let machining_setup = reloaded.setups.get(1).cloned();
        let pocket_sketch = reloaded.sketches.last().cloned();
        let has_both_pockets = pocket_sketch
            .as_ref()
            .is_some_and(|sk| sk.regions.len() >= 2 || sk.entities.len() >= 2);

        let fixed_bytes = fs::read(stl_dir.join("fixed_jaw.stl"))
            .map_err(|e| StepError::Assertion(format!("missing exported fixed_jaw.stl: {e}")))?;
        let movable_bytes = fs::read(stl_dir.join("movable_jaw.stl"))
            .map_err(|e| StepError::Assertion(format!("missing exported movable_jaw.stl: {e}")))?;

        let fixed_mesh =
            load_mesh_bytes("fixed_jaw.stl", &fixed_bytes, &MeshImportOptions::default())
                .map_err(|e| StepError::Assertion(format!("load exported fixed_jaw.stl: {e}")))?;
        let movable_mesh = load_mesh_bytes(
            "movable_jaw.stl",
            &movable_bytes,
            &MeshImportOptions::default(),
        )
        .map_err(|e| StepError::Assertion(format!("load exported movable_jaw.stl: {e}")))?;

        let fixed_tris = fixed_mesh.diagnostics.valid_triangle_count;
        let movable_tris = movable_mesh.diagnostics.valid_triangle_count;

        Ok(DriverSoftJawOutcome {
            plan: None,
            machining_setup,
            pocket_sketch,
            has_both_pockets,
            fixed_jaw_stl: Some(fixed_bytes),
            movable_jaw_stl: Some(movable_bytes),
            fixed_jaw_triangle_count: fixed_tris,
            movable_jaw_triangle_count: movable_tris,
        })
    }

    fn validate_project(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        _cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError> {
        let (dir, proj_path) = if let Some(existing_dir) = project_dir {
            let p = existing_dir.join("cli_validate.chip.toml");
            project
                .save_to_path(&p)
                .map_err(|e| StepError::Execution(format!("save project for CLI validate: {e}")))?;
            (existing_dir.to_path_buf(), p)
        } else {
            self.write_project_and_optional_model("bdd_cli_validate", project, model_bytes)?
        };

        let mut args = vec![
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ];

        if let Some(m) = machine_override {
            // Exercise `chipcutter machines list` and `chipcutter machines inspect <id>` for built-ins!
            if m.is_builtin {
                let list_out = Self::run_cli(&[
                    "chipcutter".to_string(),
                    "machines".to_string(),
                    "list".to_string(),
                ]);
                if !list_out.success() || !list_out.stdout.contains(&m.id) {
                    return Err(StepError::Assertion(format!(
                        "`chipcutter machines list` did not list built-in machine '{}'",
                        m.id
                    )));
                }
                let insp_out = Self::run_cli(&[
                    "chipcutter".to_string(),
                    "machines".to_string(),
                    "inspect".to_string(),
                    m.id.clone(),
                ]);
                if !insp_out.success() || !insp_out.stdout.contains(&m.name) {
                    return Err(StepError::Assertion(format!(
                        "`chipcutter machines inspect {}` did not report machine name '{}'",
                        m.id, m.name
                    )));
                }
                args.push("--machine".to_string());
                args.push(m.id.clone());
            } else {
                let m_path = dir.join(format!("{}.machine.toml", m.id));
                export_machine_to_path(m, &m_path)
                    .map_err(|e| StepError::Execution(format!("export machine override: {e}")))?;
                args.push("--machine".to_string());
                args.push(m_path.to_string_lossy().into_owned());
            }
        }

        let out = Self::run_cli(&args);
        let parsed: ValidateReportCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `chipcutter validate --json` output: {e}\nexit={}\nstdout:\n{}\nstderr:\n{}",
                out.exit_code, out.stdout, out.stderr
            ))
        })?;
        if out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate --json` exit_code={} disagrees with passed={}",
                out.exit_code, parsed.passed
            )));
        }
        Ok(ProjectValidationReport {
            diagnostics: parsed.diagnostics,
        })
    }

    fn analyze_machinability(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        _cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        let (dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_physics", project, None)?;

        let machine_arg = if machine.is_builtin {
            machine.id.clone()
        } else {
            let p = dir.join(format!("{}.machine.toml", machine.id));
            export_machine_to_path(machine, &p)
                .map_err(|e| StepError::Execution(format!("export machine for physics: {e}")))?;
            p.to_string_lossy().into_owned()
        };

        // 1. Exercise human-readable `--physics` (must exit 0 when project structure is valid)
        let phys_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--machine".to_string(),
            machine_arg.clone(),
            "--physics".to_string(),
        ]);
        if !phys_out.success() || !phys_out.stdout.contains("Machinability & Cutting Physics") {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate --physics` failed or omitted physics header (exit {}):\nstdout:\n{}\nstderr:\n{}",
                phys_out.exit_code, phys_out.stdout, phys_out.stderr
            )));
        }

        // 2. Exercise `--strict-physics --json` and verify exit code matches critical findings!
        let strict_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--machine".to_string(),
            machine_arg,
            "--strict-physics".to_string(),
            "--json".to_string(),
        ]);
        let parsed: ValidateReportCliJson =
            serde_json::from_str(&strict_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `validate --strict-physics --json`: {e}\nstdout:\n{}\nstderr:\n{}",
                    strict_out.stdout, strict_out.stderr
                ))
            })?;
        if strict_out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`validate --strict-physics --json` exit_code={} disagrees with passed={}",
                strict_out.exit_code, parsed.passed
            )));
        }
        let physics = parsed.physics.ok_or_else(|| {
            StepError::Assertion(
                "`validate --strict-physics --json` omitted `physics` payload".to_string(),
            )
        })?;
        let expect_strict_pass = physics.critical_count == 0;
        if strict_out.success() != expect_strict_pass {
            return Err(StepError::Assertion(format!(
                "`validate --strict-physics` exit_code={} inconsistent with critical_count={}",
                strict_out.exit_code, physics.critical_count
            )));
        }
        Ok(physics)
    }

    fn open_project_file(&mut self, path: &Path) -> Result<DriverProjectOpenOutcome, StepError> {
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "project".to_string(),
            "info".to_string(),
            path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ]);
        if out.success() {
            let _val: serde_json::Value = serde_json::from_str(&out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `project info --json`: {e}\nstdout: {}",
                    out.stdout
                ))
            })?;
            let loaded = ProjectDocument::load_from_path(path)
                .map_err(|e| StepError::Execution(format!("reload validated project: {e}")))?;
            return Ok(DriverProjectOpenOutcome::Loaded(Box::new(loaded)));
        }
        let msg = if out.stderr.trim().is_empty() {
            out.stdout.trim().to_string()
        } else {
            out.stderr.trim().to_string()
        };
        let lower = msg.to_ascii_lowercase();
        if lower.contains("unsupported") && lower.contains("schema version") {
            let found = msg
                .split("schema version")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .and_then(|tok| tok.parse::<u32>().ok());
            Ok(DriverProjectOpenOutcome::UnsupportedVersion {
                found,
                message: msg,
            })
        } else if lower.contains("parse") || lower.contains("toml") {
            Ok(DriverProjectOpenOutcome::ParseError(msg))
        } else {
            Ok(DriverProjectOpenOutcome::OtherError(msg))
        }
    }

    fn simulate_setup(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError> {
        if !req.project.models.is_empty() && req.model_bytes.is_none() {
            return Err(unsupported(
                DriverKind::Cli,
                "simulate_setup (missing model bytes for 3D project)",
            ));
        }
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_sim_setup",
            req.project,
            req.model_bytes,
        )?;
        let report_path = dir.join("sim_report.json");
        let setup_id = req
            .project
            .setups
            .get(req.setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{}", req.setup_idx)))?;
        let tol_mm = req.tolerance_mm.unwrap_or(req.verify_config.gouge_tol_mm);

        let mut args = vec![
            "chipcutter".to_string(),
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id.clone(),
            "--engine".to_string(),
            sim_engine_cli_arg(req.engine).to_string(),
            "--resolution".to_string(),
            sim_resolution_cli_arg(req.resolution).to_string(),
            "--backend".to_string(),
            "cpu".to_string(),
            "--tolerance".to_string(),
            format!("{tol_mm}"),
            "--report".to_string(),
            report_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ];
        if req.initial_stock_from_part {
            args.push("--initial-stock-from-part".to_string());
        }
        if req.smooth_preview {
            args.push("--smooth-preview".to_string());
        }
        if req.verify_tabs {
            args.push("--verify-tabs".to_string());
        }
        for &(origin, dir_v) in &req.probe_rays {
            args.push("--probe-ray".to_string());
            args.push(format!(
                "{},{},{},{},{},{}",
                origin.x, origin.y, origin.z, dir_v.x, dir_v.y, dir_v.z
            ));
        }
        if (req.verify_config.gouge_tol_mm - 0.05).abs() > 1e-6 {
            args.push("--gouge-tol".to_string());
            args.push(format!("{}", req.verify_config.gouge_tol_mm));
        }
        for &(u_min, u_max) in &req.rotary_u_zones {
            args.push("--rotary-u-zone".to_string());
            args.push(format!("{u_min},{u_max}"));
        }
        if let Some(cl_ops) = req.cl_override {
            let setup = &req.project.setups[req.setup_idx];
            let mut ops_map = BTreeMap::new();
            let mut op_ids = Vec::with_capacity(cl_ops.len());
            for (op_id, tp) in cl_ops {
                let op_meta = setup.operations.iter().find(|o| &o.id == op_id);
                let op_name = op_meta.map_or_else(|| op_id.clone(), |o| o.name.clone());
                let op_kind =
                    op_meta.map_or_else(|| "Custom".to_string(), |o| o.kind.label().to_string());
                op_ids.push(op_id.clone());
                ops_map.insert(
                    op_id.clone(),
                    ClExportOperationCliJson {
                        setup_id: setup.id.clone(),
                        setup_name: setup.name.clone(),
                        op_id: op_id.clone(),
                        op_name,
                        op_kind,
                        toolpath: tp.clone(),
                    },
                );
            }
            let bundle = ClExportBundleCliJson {
                schema_version: 1,
                project_name: req.project.project_name.clone(),
                setups: vec![ClExportSetupCliJson {
                    setup_id: setup.id.clone(),
                    setup_name: setup.name.clone(),
                    operation_ids: op_ids,
                }],
                operations: ops_map,
            };
            let cl_path = dir.join("cl_override.json");
            let cl_json = serde_json::to_string_pretty(&bundle)
                .map_err(|e| StepError::Execution(format!("serialize cl_override bundle: {e}")))?;
            Self::write_file(&cl_path, cl_json.as_bytes())?;
            args.push("--cl-bundle".to_string());
            args.push(cl_path.to_string_lossy().into_owned());
        }

        let out = Self::run_cli(&args);

        let parsed: ProjectSimReportCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `chipcutter simulate --json`: {e}\nexit={}\nstdout:\n{}\nstderr:\n{}",
                out.exit_code, out.stdout, out.stderr
            ))
        })?;
        if out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`chipcutter simulate --json` exit_code={} disagrees with passed={}",
                out.exit_code, parsed.passed
            )));
        }
        let report_raw = fs::read_to_string(&report_path).map_err(|e| {
            StepError::Assertion(format!(
                "`chipcutter simulate --report` did not write readable JSON report file: {e}"
            ))
        })?;
        let report_file_parsed: ProjectSimReportCliJson = serde_json::from_str(&report_raw)
            .map_err(|e| {
                StepError::Assertion(format!(
                    "`chipcutter simulate --report` wrote invalid JSON: {e}"
                ))
            })?;
        if report_file_parsed.passed != parsed.passed {
            return Err(StepError::Assertion(
                "`chipcutter simulate --report` file disagrees with stdout `--json`".to_string(),
            ));
        }

        let setup_rep = parsed.setups.into_iter().next().ok_or_else(|| {
            StepError::Assertion(format!(
                "`chipcutter simulate --setup {setup_id} --json` returned 0 setup reports"
            ))
        })?;
        if let Some(err_rep) = &setup_rep.error_report {
            if err_rep.total_error_volume_mm3 < 0.0 || err_rep.rms_error_mm < 0.0 {
                return Err(StepError::Assertion(format!(
                    "`chipcutter simulate --json` emitted negative error metrics: {err_rep:?}"
                )));
            }
            if !req.project.setups[req.setup_idx].operations.is_empty()
                && req.cl_override.is_none()
                && err_rep.per_operation.is_empty()
            {
                return Err(StepError::Assertion(
                    "`chipcutter simulate --json` error_report missing `per_operation` entries"
                        .to_string(),
                ));
            }
        }
        Ok(convert_sim_report(setup_rep))
    }

    fn simulate_all_setups(
        &mut self,
        project: &mut ProjectDocument,
        _cad_doc: &CadDocument,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        let Some((model_name, bytes)) = model_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "simulate_all_setups (missing model bytes)",
            ));
        };
        let (_dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_sim_all",
            project,
            Some((model_name, bytes)),
        )?;

        // 1. JSON mode with `--all-setups`
        let json_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--engine".to_string(),
            "tri-dexel".to_string(),
            "--backend".to_string(),
            "cpu".to_string(),
            "--all-setups".to_string(),
            "--json".to_string(),
        ]);
        if !json_out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter simulate --all-setups --json` failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
                json_out.exit_code, json_out.stdout, json_out.stderr
            )));
        }
        let parsed: ProjectSimReportCliJson =
            serde_json::from_str(&json_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `simulate --all-setups --json`: {e}\nstdout:\n{}",
                    json_out.stdout
                ))
            })?;
        if !parsed.passed {
            return Err(StepError::Assertion(
                "`simulate --all-setups --json` reported passed=false".to_string(),
            ));
        }
        if parsed.cumulative_error_report.is_none() {
            return Err(StepError::Assertion(
                "`simulate --all-setups --json` missing `cumulative_error_report`".to_string(),
            ));
        }

        // 2. Human-readable text mode with `--all-setups`
        let txt_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "simulate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--engine".to_string(),
            "tri-dexel".to_string(),
            "--backend".to_string(),
            "cpu".to_string(),
            "--all-setups".to_string(),
        ]);
        if !txt_out.success()
            || !txt_out.stdout.contains("carried over from")
            || !txt_out.stdout.contains("Cumulative Multi-Setup Metrology")
            || !txt_out.stdout.contains("Error Volume:")
            || !txt_out.stdout.contains("RMS=")
        {
            return Err(StepError::Assertion(format!(
                "`simulate --all-setups` text output missing expected carryover/metrology headers:\n{}",
                txt_out.stdout
            )));
        }

        Ok(parsed.setups.into_iter().map(convert_sim_report).collect())
    }

    fn post_project_setup(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError> {
        if !req.project.models.is_empty() && req.model_bytes.is_none() {
            return Err(unsupported(
                DriverKind::Cli,
                "post_project_setup (missing model bytes for 3D project)",
            ));
        }
        let (dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_build", req.project, req.model_bytes)?;
        let out_dir = dir.join("gcode_out");

        // Write custom post profile to a `.post.toml` file when not built-in (or modified clone).
        let post_arg = if req.post_profile.is_builtin {
            req.post_profile.id.clone()
        } else {
            let post_path = dir.join(format!("{}.post.toml", req.post_profile.id));
            let toml_text = toml::to_string_pretty(req.post_profile)
                .map_err(|e| StepError::Execution(format!("serialize custom post profile: {e}")))?;
            Self::write_file(&post_path, toml_text.as_bytes())?;
            post_path.to_string_lossy().into_owned()
        };

        let setup_id = req
            .project
            .setups
            .get(req.setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{}", req.setup_idx)))?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "build".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            out_dir.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id,
            "--post".to_string(),
            post_arg,
            "--allow-warnings".to_string(),
        ]);
        if !out.success() {
            let msg = if out.stderr.trim().is_empty() {
                out.stdout.trim().to_string()
            } else {
                out.stderr.trim().to_string()
            };
            return Ok(Err(msg));
        }

        let summary_text = fs::read_to_string(out_dir.join("build_summary.json")).map_err(|e| {
            StepError::Assertion(format!(
                "`chipcutter build` succeeded but did not write build_summary.json: {e}"
            ))
        })?;
        let summary: BuildSummaryCliJson = serde_json::from_str(&summary_text)
            .map_err(|e| StepError::Assertion(format!("parse build_summary.json failed: {e}")))?;

        let mut files = Vec::with_capacity(summary.files.len());
        for entry in summary.files {
            let content = fs::read_to_string(out_dir.join(&entry.filename)).map_err(|e| {
                StepError::Assertion(format!(
                    "read emitted G-code file '{}': {e}",
                    entry.filename
                ))
            })?;
            files.push(PostOutputFile {
                filename: entry.filename,
                content,
                line_count: entry.line_count,
                max_line_chars: entry.max_line_chars,
                tool_numbers: entry.tool_numbers,
                operation_names: entry.operation_names,
                est_time_sec: entry.est_time_sec,
                warnings: entry.warnings,
            });
        }

        Ok(Ok(files))
    }

    fn run_cli_build_on_disk(
        &mut self,
        project_path: &Path,
        output_dir: &Path,
    ) -> Result<CliRunOutput, StepError> {
        Ok(Self::run_cli(&[
            "chipcutter".to_string(),
            "build".to_string(),
            project_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            output_dir.to_string_lossy().into_owned(),
        ]))
    }

    fn pack_and_unpack_bundle(
        &mut self,
        _project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError> {
        let proj_path = src_dir.join("job.chip.toml");

        let pack_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "bundle".to_string(),
            "pack".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            archive_path.to_string_lossy().into_owned(),
        ]);
        if !pack_out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter bundle pack` failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
                pack_out.exit_code, pack_out.stdout, pack_out.stderr
            )));
        }

        // Validate directly against the packed `.chipz` archive!
        let val_chipz = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            archive_path.to_string_lossy().into_owned(),
        ]);
        if !val_chipz.success() {
            return Err(StepError::Assertion(format!(
                "`chipcutter validate <archive.chipz>` failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
                val_chipz.exit_code, val_chipz.stdout, val_chipz.stderr
            )));
        }

        let unpack_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "bundle".to_string(),
            "unpack".to_string(),
            archive_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            extract_dir.to_string_lossy().into_owned(),
        ]);
        if !unpack_out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter bundle unpack` failed (exit {}):\nstdout:\n{}\nstderr:\n{}",
                unpack_out.exit_code, unpack_out.stdout, unpack_out.stderr
            )));
        }

        let unpacked_project = ProjectDocument::load_from_path(
            &extract_dir.join("project.chip.toml"),
        )
        .map_err(|e| StepError::Execution(format!("load unpacked project.chip.toml: {e}")))?;

        let count_files = |sub: &str| -> usize {
            fs::read_dir(extract_dir.join(sub))
                .map(|rd| rd.filter_map(Result::ok).count())
                .unwrap_or(0)
        };

        Ok(DriverBundleRoundtripOutcome {
            model_count: count_files("models"),
            custom_post_count: count_files("posts"),
            custom_machine_count: count_files("machines"),
            unpacked_project,
            extract_dir: extract_dir.to_path_buf(),
        })
    }

    fn attempt_unpack_bundle(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "bundle".to_string(),
            "unpack".to_string(),
            archive_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            extract_dir.to_string_lossy().into_owned(),
        ]);
        if out.success() {
            return Ok(Ok(()));
        }
        let msg = if out.stderr.trim().is_empty() {
            out.stdout.trim().to_string()
        } else {
            out.stderr.trim().to_string()
        };
        let lower = msg.to_ascii_lowercase();
        let is_unsafe_path = lower.contains("unsafe")
            || lower.contains("zip-slip")
            || lower.contains("traversal")
            || lower.contains("absolute path");
        Ok(Err(DriverUnsafeBundleError {
            is_unsafe_path,
            message: msg,
        }))
    }

    fn import_fusion_tools(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        let dir = self.alloc_workspace("bdd_cli_fusion_import")?;
        let in_path = dir.join(format!("fusion_lib.{file_ext}"));
        let out_path = dir.join("imported.tools.toml");
        Self::write_file(&in_path, raw_bytes)?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "tools".to_string(),
            "import-fusion".to_string(),
            in_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            out_path.to_string_lossy().into_owned(),
            "--name".to_string(),
            lib_name.to_string(),
        ]);
        if !out.success() {
            let msg = if out.stderr.trim().is_empty() {
                out.stdout.trim().to_string()
            } else {
                out.stderr.trim().to_string()
            };
            let lower = msg.to_ascii_lowercase();
            if lower.contains("unsafe") || lower.contains("traversal") || lower.contains("..") {
                return Ok(Err(FusionImportError::UnsafeArchiveEntry {
                    entry_path: msg,
                }));
            }
            return Ok(Err(synthetic_json_error()));
        }

        let library = ToolLibrary::load_from_path(&out_path)
            .map_err(|e| StepError::Execution(format!("load exported .tools.toml: {e}")))?;
        let imported_tool_count = library.tools.len();
        let imported_preset_count: usize = library.tools.iter().map(|t| t.presets.len()).sum();
        let warnings: Vec<String> = out
            .stdout
            .lines()
            .filter_map(|l| {
                l.trim()
                    .strip_prefix("[WARN]")
                    .map(|r| r.trim().to_string())
            })
            .collect();

        Ok(Ok(FusionImportReport {
            library,
            imported_tool_count,
            imported_preset_count,
            warnings,
        }))
    }

    fn generate_project(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        if !req.project.models.is_empty() && req.model_bytes.is_none() {
            return Err(unsupported(
                DriverKind::Cli,
                "generate_project (missing model bytes for 3D project)",
            ));
        }
        let (dir, proj_path) = self.write_project_and_optional_model(
            "bdd_cli_generate",
            req.project,
            req.model_bytes,
        )?;
        let cl_path = dir.join("generated_cl.json");

        let mut args = vec![
            "chipcutter".to_string(),
            "generate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--emit-cl".to_string(),
            cl_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ];
        if let Some(sf) = req.setup_filter {
            args.push("--setup".to_string());
            args.push(sf.to_string());
        }
        if let Some(of) = req.op_filter {
            args.push("--op".to_string());
            args.push(of.to_string());
        }

        let out = Self::run_cli(&args);
        let parsed: GenerateReportCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `chipcutter generate --json`: {e}\nexit={}\nstdout:\n{}\nstderr:\n{}",
                out.exit_code, out.stdout, out.stderr
            ))
        })?;
        if out.success() != parsed.passed {
            return Err(StepError::Assertion(format!(
                "`chipcutter generate --json` exit_code={} disagrees with passed={}",
                out.exit_code, parsed.passed
            )));
        }

        let mut generated = Vec::new();
        if cl_path.exists() {
            let cl_raw = fs::read_to_string(&cl_path).map_err(|e| {
                StepError::Assertion(format!(
                    "read emitted CL bundle '{}': {e}",
                    cl_path.display()
                ))
            })?;
            let bundle: ClExportBundleCliJson = serde_json::from_str(&cl_raw)
                .map_err(|e| StepError::Assertion(format!("parse emitted CL bundle JSON: {e}")))?;

            for setup in &mut req.project.setups {
                let setup_name = setup.name.clone();
                for op in &mut setup.operations {
                    let op_id = op.id.clone();
                    let op_name = op.name.clone();
                    if let Some(cl_op) = bundle.operations.get(&op_id) {
                        let tp_arc = Arc::new(cl_op.toolpath.clone());
                        op.runtime_status = OperationStatus::Clean;
                        generated.push((
                            format!("Setup '{setup_name}' -> Op '{op_name}'"),
                            op_id,
                            tp_arc,
                        ));
                    }
                }
            }

            // Insert generated toolpaths into `req.cache` keyed by current input hash
            for (s_idx, setup) in req.project.setups.iter().enumerate() {
                for (o_idx, op) in setup.operations.iter().enumerate() {
                    if let Some((_, _, tp_arc)) = generated.iter().find(|(_, id, _)| id == &op.id)
                        && let Some(hash) = compute_operation_input_hash(
                            req.project,
                            s_idx,
                            o_idx,
                            req.cad_revision,
                        )
                    {
                        req.cache.insert(op.id.clone(), hash, Arc::clone(tp_arc));
                    }
                }
            }
        }

        let errors: Vec<(String, String)> = parsed
            .errors
            .into_iter()
            .map(|e| (e.scope, e.message))
            .collect();

        Ok(DriverGenerateOutcome { generated, errors })
    }

    fn suppress_operation(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_op_suppress", project, model_bytes)?;
        let setup_id = project
            .setups
            .get(setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "op".to_string(),
            "suppress".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id,
            "--op".to_string(),
            op_id.to_string(),
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter op suppress` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload project after op suppress: {e}")))?;
        *project = reloaded;
        Ok(())
    }

    fn edit_operation_stepdown(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<String>, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_op_edit", project, model_bytes)?;
        let setup_id = project
            .setups
            .get(setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "op".to_string(),
            "edit".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id,
            "--op".to_string(),
            op_id.to_string(),
            "--stepdown".to_string(),
            format!("{stepdown_mm}"),
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter op edit` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let parsed: OpEditCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `op edit --json`: {e}\nstdout: {}",
                out.stdout
            ))
        })?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload project after op edit: {e}")))?;
        if let Some(setup) = reloaded.setups.get_mut(setup_idx) {
            for op in &mut setup.operations {
                if parsed.invalidated_op_ids.iter().any(|id| id == &op.id) {
                    op.runtime_status = OperationStatus::Dirty;
                } else {
                    op.runtime_status = OperationStatus::Clean;
                }
            }
        }
        *project = reloaded;
        Ok(parsed.invalidated_op_ids)
    }

    fn measure_single_bore(
        &mut self,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        let Some((name, bytes)) = model_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "measure_single_bore (missing model bytes)",
            ));
        };
        let dir = self.alloc_workspace("bdd_cli_measure_bore")?;
        let model_path = dir.join(name);
        Self::write_file(&model_path, bytes)?;
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "measure".to_string(),
            model_path.to_string_lossy().into_owned(),
            "--bore".to_string(),
            face_id.0.to_string(),
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter measure --bore` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let parsed: MeasureReportCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `measure --bore --json`: {e}\nstdout: {}",
                out.stdout
            ))
        })?;
        Ok(measure_payload_to_result(parsed.measurement))
    }

    fn measure_bore_pair(
        &mut self,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        let Some((name, bytes)) = model_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "measure_bore_pair (missing model bytes)",
            ));
        };
        let dir = self.alloc_workspace("bdd_cli_measure_bores")?;
        let model_path = dir.join(name);
        Self::write_file(&model_path, bytes)?;
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "measure".to_string(),
            model_path.to_string_lossy().into_owned(),
            "--bores".to_string(),
            format!("{},{}", face_a.0, face_b.0),
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter measure --bores` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let parsed: MeasureReportCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `measure --bores --json`: {e}\nstdout: {}",
                out.stdout
            ))
        })?;
        Ok(measure_payload_to_result(parsed.measurement))
    }

    fn measure_face_pair(
        &mut self,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        let Some((name, bytes)) = model_bytes else {
            return Err(unsupported(
                DriverKind::Cli,
                "measure_face_pair (missing model bytes)",
            ));
        };
        let dir = self.alloc_workspace("bdd_cli_measure_faces")?;
        let model_path = dir.join(name);
        Self::write_file(&model_path, bytes)?;
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "measure".to_string(),
            model_path.to_string_lossy().into_owned(),
            "--faces".to_string(),
            format!("{},{}", face_a.0, face_b.0),
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter measure --faces` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let parsed: MeasureReportCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `measure --faces --json`: {e}\nstdout: {}",
                out.stdout
            ))
        })?;
        Ok(measure_payload_to_result(parsed.measurement))
    }

    fn analyze_tool_reach(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError> {
        if !project.models.is_empty() && model_bytes.is_none() {
            return Err(unsupported(
                DriverKind::Cli,
                "analyze_tool_reach (missing model bytes for 3D project)",
            ));
        }
        let mut proj_copy = project.clone();
        proj_copy.ensure_tool_embedded(tool);
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_reach", &proj_copy, model_bytes)?;
        let setup_id = proj_copy
            .setups
            .get(setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "reach".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id,
            "--tool".to_string(),
            tool.id.0.clone(),
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter reach --json` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let parsed: ReachReportCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `chipcutter reach --json`: {e}\nstdout: {}",
                out.stdout
            ))
        })?;
        Ok(ReachAnalysisResult {
            tool_name: parsed.tool_name,
            tool_diameter_mm: parsed.tool_diameter_mm,
            tool_flute_length_mm: parsed.tool_flute_length_mm,
            tool_effective_reach_mm: parsed.tool_effective_reach_mm,
            tool_stickout_length_mm: parsed.tool_stickout_length_mm,
            min_internal_radius_mm: parsed.min_internal_radius_mm,
            has_sharp_internal_corners: parsed.has_sharp_internal_corners,
            max_feature_depth_mm: parsed.max_feature_depth_mm,
            amber_count: parsed.amber_count,
            crimson_count: parsed.crimson_count,
            tight_corner_count: parsed.tight_corner_count,
            narrow_slot_count: parsed.narrow_slot_count,
            flute_exceeded_count: parsed.flute_exceeded_count,
            stickout_exceeded_count: parsed.stickout_exceeded_count,
            highlight_faces: parsed
                .face_issues
                .into_iter()
                .map(|f| ReachHighlightFace {
                    face_id: f.face_id.map(FaceId),
                    kind: parse_reach_issue_kind(&f.kind),
                    severity: parse_reach_severity(&f.severity),
                    triangles_world: Vec::new(),
                    measured_value_mm: f.measured_value_mm,
                    limit_value_mm: f.limit_value_mm,
                    detail: f.detail,
                })
                .collect(),
            highlight_edges: Vec::new(),
        })
    }

    fn apply_machinability_fixes(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        _cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError> {
        let (dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_advisor_fix", project, model_bytes)?;
        let fixed_path = dir.join("advisor_fixed.chip.toml");
        let machine_arg = if machine.is_builtin {
            machine.id.clone()
        } else {
            let mp = dir.join(format!("{}.machine.toml", machine.id));
            export_machine_to_path(machine, &mp)
                .map_err(|e| StepError::Execution(format!("export custom machine: {e}")))?;
            mp.to_string_lossy().into_owned()
        };

        // 1. Run `chipcutter advisor check --json`
        let chk_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "advisor".to_string(),
            "check".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--machine".to_string(),
            machine_arg.clone(),
            "--json".to_string(),
        ]);
        if !chk_out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter advisor check --json` failed (exit {}):\nstdout: {}\nstderr: {}",
                chk_out.exit_code, chk_out.stdout, chk_out.stderr
            )));
        }
        let before: ProjectMachinabilityReport =
            serde_json::from_str(&chk_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `advisor check --json`: {e}\nstdout: {}",
                    chk_out.stdout
                ))
            })?;

        // 2. Run `chipcutter advisor fix [--all] -o fixed.chip.toml --json`
        let mut fix_args = vec![
            "chipcutter".to_string(),
            "advisor".to_string(),
            "fix".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--machine".to_string(),
            machine_arg,
            "-o".to_string(),
            fixed_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ];
        if apply_all {
            fix_args.push("--all".to_string());
        }
        let fix_out = Self::run_cli(&fix_args);
        if !fix_out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter advisor fix --json` failed (exit {}):\nstdout: {}\nstderr: {}",
                fix_out.exit_code, fix_out.stdout, fix_out.stderr
            )));
        }
        let fix_rep: AdvisorFixReportCliJson =
            serde_json::from_str(&fix_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `advisor fix --json`: {e}\nstdout: {}",
                    fix_out.stdout
                ))
            })?;

        let reloaded = ProjectDocument::load_from_path(&fixed_path)
            .map_err(|e| StepError::Execution(format!("reload fixed project: {e}")))?;
        *project = reloaded;

        Ok(DriverAdvisorFixOutcome {
            before,
            after: fix_rep.after_report,
            applied_count: fix_rep.applied_count,
        })
    }

    fn calculate_feeds_and_speeds(
        &mut self,
        req: &DriverFeedsCalcRequest,
    ) -> Result<DriverFeedsCalcResult, StepError> {
        let run_calc = |extra: &[(&str, String)]| -> Result<ToolsCalcCliJson, StepError> {
            let mut args = vec![
                "chipcutter".to_string(),
                "tools".to_string(),
                "calc".to_string(),
                "--diameter".to_string(),
                format!("{}", req.diameter_mm),
                "--flutes".to_string(),
                format!("{}", req.flutes),
                "--json".to_string(),
            ];
            for (k, v) in extra {
                args.push((*k).to_string());
                args.push(v.clone());
            }
            let out = Self::run_cli(&args);
            if !out.success() {
                return Err(StepError::Execution(format!(
                    "`chipcutter tools calc` failed (exit {}):\nstdout: {}\nstderr: {}",
                    out.exit_code, out.stdout, out.stderr
                )));
            }
            serde_json::from_str(&out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `tools calc --json`: {e}\nstdout: {}",
                    out.stdout
                ))
            })
        };

        let to_preset = |c: &ToolsCalcCliJson| CuttingPreset {
            id: "cli_calc".to_string(),
            name: "CLI Calc".to_string(),
            material: "Aluminum 6061".to_string(),
            spindle_rpm: c.spindle_rpm,
            surface_speed_m_min: c.surface_speed_m_min,
            chipload_mm_tooth: c.chipload_mm_tooth,
            cutting_feed_mm_min: c.cutting_feed_mm_min,
            lead_feed_mm_min: c.lead_feed_mm_min,
            ramp_feed_mm_min: c.ramp_feed_mm_min,
            plunge_feed_mm_min: c.plunge_feed_mm_min,
            default_stepdown_mm: req.diameter_mm * 0.5,
            default_stepover_mm: req.stepover_mm,
            optimal_load_mm: None,
            coolant_override: None,
        };

        let base = run_calc(&[
            ("--sfm", format!("{}", req.vc_initial_m_min)),
            ("--chipload", format!("{}", req.fz_initial_mm_tooth)),
            ("--ae", format!("{}", req.stepover_mm)),
            ("--max-thinning-mult", "2.5".to_string()),
        ])?;
        let no_thin = run_calc(&[
            ("--sfm", format!("{}", req.vc_initial_m_min)),
            ("--chipload", format!("{}", req.fz_initial_mm_tooth)),
            ("--ae", format!("{}", req.diameter_mm * 0.55)),
            ("--max-thinning-mult", "2.5".to_string()),
        ])?;
        let vc_lock = run_calc(&[
            ("--sfm", format!("{}", req.vc_updated_m_min)),
            ("--chipload", format!("{}", req.fz_initial_mm_tooth)),
        ])?;
        let vc_unlock = run_calc(&[
            ("--sfm", format!("{}", req.vc_updated_m_min)),
            ("--feed", format!("{}", base.cutting_feed_mm_min)),
        ])?;
        let rpm_upd = run_calc(&[
            ("--rpm", format!("{}", req.rpm_updated)),
            ("--chipload", format!("{}", req.fz_initial_mm_tooth)),
        ])?;
        let fz_upd = run_calc(&[
            ("--sfm", format!("{}", req.vc_initial_m_min)),
            ("--chipload", format!("{}", req.fz_updated_mm_tooth)),
        ])?;
        let vf_upd = run_calc(&[
            ("--sfm", format!("{}", req.vc_initial_m_min)),
            ("--feed", format!("{}", req.vf_updated_mm_min)),
        ])?;

        let thinning_hint = base.radial_thinning.as_ref().and_then(|rt| {
            rt.thinning_active.then_some(ChipThinningHint {
                thickness_ratio: rt.thickness_ratio,
                actual_hex_mm: rt.actual_hex_mm,
                compensated_feed_mm_min: rt.uncapped_hint_feed_mm_min,
            })
        });
        let no_thinning_hint = no_thin.radial_thinning.as_ref().and_then(|rt| {
            rt.thinning_active.then_some(ChipThinningHint {
                thickness_ratio: rt.thickness_ratio,
                actual_hex_mm: rt.actual_hex_mm,
                compensated_feed_mm_min: rt.uncapped_hint_feed_mm_min,
            })
        });
        let adaptive_feed = base
            .radial_thinning
            .as_ref()
            .map_or(base.cutting_feed_mm_min, |rt| rt.compensated_feed_mm_min);

        Ok(DriverFeedsCalcResult {
            preset_after_vc_lock: to_preset(&vc_lock),
            preset_after_vc_unlock: to_preset(&vc_unlock),
            preset_after_rpm: to_preset(&rpm_upd),
            preset_after_fz: to_preset(&fz_upd),
            preset_after_vf: to_preset(&vf_upd),
            thinning_hint,
            no_thinning_hint,
            adaptive_feed,
        })
    }

    fn match_material_preset(
        &mut self,
        tool: &Tool,
        material_id: &str,
    ) -> Result<Option<String>, StepError> {
        let mut proj = ProjectDocument::new("Preset Match Temp");
        proj.ensure_tool_embedded(tool);
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_match_preset", &proj, None)?;
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "tools".to_string(),
            "match-preset".to_string(),
            "--tool".to_string(),
            tool.id.0.clone(),
            "--project".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--material".to_string(),
            material_id.to_string(),
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter tools match-preset` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let parsed: MatchPresetCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `tools match-preset --json`: {e}\nstdout: {}",
                out.stdout
            ))
        })?;
        Ok(parsed.matched_preset.map(|p| p.id))
    }

    fn exercise_material_preset_workflow(
        &mut self,
        manual_rpm_override: f64,
        expected_doc_rpm: f64,
        expected_doc_feed: f64,
    ) -> Result<DriverMaterialWorkflowOutcome, StepError> {
        let dir = self.alloc_workspace("bdd_cli_mat_workflow")?;
        let proj_path = dir.join("atc_mat.chip.toml");
        let switched_path = dir.join("atc_mat_switched.chip.toml");

        // 1. `chipcutter project new --machine carvera --material aluminum-6063-t5 --pure-2d`
        let new_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "project".to_string(),
            "new".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--machine".to_string(),
            CARVERA_MACHINE_ID.to_string(),
            "--material".to_string(),
            ALUMINUM_6063_T5_ID.to_string(),
            "--pure-2d".to_string(),
            "--json".to_string(),
        ]);
        if !new_out.success() {
            return Err(StepError::Execution(format!(
                "`project new` failed:\nstderr: {}",
                new_out.stderr
            )));
        }
        let initial_doc = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("load created ATC project: {e}")))?;
        let effective_initial_material_id = initial_doc.effective_workpiece_material().id.clone();

        // 2. `chipcutter op add --strategy pocket-2d` & `adaptive-2d`
        for strat in ["pocket-2d", "adaptive-2d"] {
            let add_out = Self::run_cli(&[
                "chipcutter".to_string(),
                "op".to_string(),
                "add".to_string(),
                proj_path.to_string_lossy().into_owned(),
                "--strategy".to_string(),
                strat.to_string(),
                "--json".to_string(),
            ]);
            if !add_out.success() {
                return Err(StepError::Execution(format!(
                    "`op add --strategy {strat}` failed:\nstderr: {}",
                    add_out.stderr
                )));
            }
        }
        let after_add = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("load project after op add: {e}")))?;
        let op0_id = after_add.setups[0].operations[0].id.clone();
        let op0_initial_preset = after_add.setups[0].operations[0].preset_id.clone();
        let op1_initial_preset = after_add.setups[0].operations[1].preset_id.clone();

        // 3. Apply manual spindle RPM override via `chipcutter op edit`
        let edit_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "op".to_string(),
            "edit".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--op".to_string(),
            op0_id.clone(),
            "--rpm".to_string(),
            format!("{manual_rpm_override}"),
            "--json".to_string(),
        ]);
        if !edit_out.success() {
            return Err(StepError::Execution(format!(
                "`op edit --rpm` failed:\nstderr: {}",
                edit_out.stderr
            )));
        }

        // 4. Switch material to 6061-T6 and apply matching presets (`-o switched_path` keeps pre-switch snapshot for undo!)
        let sw_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "project".to_string(),
            "set-properties".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--material".to_string(),
            ALUMINUM_6061_T6_ID.to_string(),
            "--apply-presets".to_string(),
            "-o".to_string(),
            switched_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ]);
        if !sw_out.success() {
            return Err(StepError::Execution(format!(
                "`project set-properties --apply-presets` failed:\nstderr: {}",
                sw_out.stderr
            )));
        }
        let after_sw = ProjectDocument::load_from_path(&switched_path)
            .map_err(|e| StepError::Execution(format!("load switched project: {e}")))?;
        let op0_preset_after_apply = after_sw.setups[0].operations[0].preset_id.clone();
        let op0_rpm_after_apply = after_sw.setups[0].operations[0].feed_overrides.spindle_rpm;

        // 5. Rollback to prior material presets via `project set-properties --material aluminum-6063-t5 --apply-presets`
        let rb_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "project".to_string(),
            "set-properties".to_string(),
            switched_path.to_string_lossy().into_owned(),
            "--material".to_string(),
            ALUMINUM_6063_T5_ID.to_string(),
            "--apply-presets".to_string(),
            "--json".to_string(),
        ]);
        if !rb_out.success() {
            return Err(StepError::Execution(format!(
                "`project set-properties` rollback failed:\nstderr: {}",
                rb_out.stderr
            )));
        }
        let after_rb = ProjectDocument::load_from_path(&switched_path)
            .map_err(|e| StepError::Execution(format!("load rolled-back project: {e}")))?;
        let op0_preset_after_undo = after_rb.setups[0].operations[0].preset_id.clone();

        // 6. Document-level 2-op test (1 unmatched with overrides + 1 already matched) via CLI
        let mut doc = ProjectDocument::new("6063 Extrusion Bracket");
        doc.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
        let carvera = builtin_carvera_machine();
        let t1 = carvera
            .tools
            .iter()
            .find(|t| t.tool_number == 1)
            .ok_or_else(|| StepError::Execution("carvera T1 missing".to_string()))?;
        let t2 = carvera
            .tools
            .iter()
            .find(|t| t.tool_number == 2)
            .ok_or_else(|| StepError::Execution("carvera T2 missing".to_string()))?;
        doc.ensure_tool_embedded(t1);
        doc.ensure_tool_embedded(t2);

        let mut dop1 = Operation::new("op1", "Pocket 1", OperationKind::Pocket2D);
        dop1.tool_id = Some(t1.id.clone());
        dop1.preset_id = Some("carvera_atc_al6061".to_string());
        dop1.feed_overrides.spindle_rpm = Some(expected_doc_rpm);
        dop1.feed_overrides.cutting_feed_mm_min = Some(expected_doc_feed);
        let mut dop2 = Operation::new("op2", "Contour 1", OperationKind::Contour2D);
        dop2.tool_id = Some(t2.id.clone());
        dop2.preset_id = Some("carvera_atc_al6063_deep".to_string());
        doc.setups[0].operations = vec![dop1, dop2];

        let doc_unmatched_before = doc.count_operations_needing_preset_match();
        let doc_path = dir.join("doc_presets.chip.toml");
        doc.save_to_path(&doc_path)
            .map_err(|e| StepError::Execution(format!("save doc_presets: {e}")))?;

        let doc_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "project".to_string(),
            "set-properties".to_string(),
            doc_path.to_string_lossy().into_owned(),
            "--material".to_string(),
            ALUMINUM_6063_T5_ID.to_string(),
            "--apply-presets".to_string(),
            "--json".to_string(),
        ]);
        if !doc_out.success() {
            return Err(StepError::Execution(format!(
                "`project set-properties --apply-presets` on doc failed:\nstderr: {}",
                doc_out.stderr
            )));
        }
        let doc_json: ProjectSetPropsCliJson =
            serde_json::from_str(&doc_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `project set-properties --json`: {e}\nstdout: {}",
                    doc_out.stdout
                ))
            })?;
        let reloaded_doc = ProjectDocument::load_from_path(&doc_path)
            .map_err(|e| StepError::Execution(format!("reload doc_presets: {e}")))?;
        let doc_unmatched_after = reloaded_doc.count_operations_needing_preset_match();
        let doc_op0 = &reloaded_doc.setups[0].operations[0];
        let doc_op1 = &reloaded_doc.setups[0].operations[1];
        let op0_changed = doc_op0.preset_id.as_deref() != Some("carvera_atc_al6061");
        let op1_unchanged = doc_op1.preset_id.as_deref() == Some("carvera_atc_al6063_deep");

        Ok(DriverMaterialWorkflowOutcome {
            effective_initial_material_id,
            op0_initial_preset,
            op1_initial_preset,
            op0_preset_after_apply,
            op0_rpm_after_apply,
            op0_preset_after_undo,
            doc_unmatched_before,
            doc_updated_count: doc_json.presets_updated,
            doc_op0_preset_after: doc_op0.preset_id.clone(),
            doc_op0_rpm_after: doc_op0.feed_overrides.spindle_rpm,
            doc_op0_feed_after: doc_op0.feed_overrides.cutting_feed_mm_min,
            doc_op0_status_after: if op0_changed {
                OperationStatus::Dirty
            } else {
                OperationStatus::Clean
            },
            doc_op1_status_after: if op1_unchanged {
                OperationStatus::Clean
            } else {
                OperationStatus::Dirty
            },
            doc_unmatched_after,
        })
    }

    fn exercise_post_profile_guards_and_clone(
        &mut self,
        builtin: &PostProfile,
        custom_id: &str,
        custom_name: &str,
        custom_decimals: usize,
    ) -> Result<DriverPostGuardOutcome, StepError> {
        let cfg_dir = self.alloc_workspace("bdd_cli_post_guard")?;
        let cfg_str = cfg_dir.to_string_lossy().into_owned();

        let classify_ro = |out: &CliRunOutput, id: &str| -> Option<PostError> {
            if out.success() {
                return None;
            }
            let txt = format!("{}\n{}", out.stdout, out.stderr).to_ascii_lowercase();
            if txt.contains("built-in") || txt.contains("read-only") || txt.contains("readonly") {
                Some(PostError::BuiltInReadOnly { id: id.to_string() })
            } else {
                Some(PostError::UnknownProfile { id_or_path: txt })
            }
        };

        // 1. Attempt edit, delete, and shadow-clone of built-in profile -> all must fail read-only!
        let edit_bi = Self::run_cli(&[
            "chipcutter".to_string(),
            "posts".to_string(),
            "edit".to_string(),
            builtin.id.clone(),
            "--coord-decimals".to_string(),
            format!("{custom_decimals}"),
            "--config-dir".to_string(),
            cfg_str.clone(),
        ]);
        let del_bi = Self::run_cli(&[
            "chipcutter".to_string(),
            "posts".to_string(),
            "delete".to_string(),
            builtin.id.clone(),
            "--config-dir".to_string(),
            cfg_str.clone(),
        ]);
        let shadow_bi = Self::run_cli(&[
            "chipcutter".to_string(),
            "posts".to_string(),
            "clone".to_string(),
            builtin.id.clone(),
            builtin.id.clone(),
            "--name".to_string(),
            "Shadow Builtin".to_string(),
            "--config-dir".to_string(),
            cfg_str.clone(),
        ]);

        // 2. Clone built-in -> custom_id, edit coord_decimals, verify via `posts list --json`
        let clone_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "posts".to_string(),
            "clone".to_string(),
            builtin.id.clone(),
            custom_id.to_string(),
            "--name".to_string(),
            custom_name.to_string(),
            "--config-dir".to_string(),
            cfg_str.clone(),
            "--json".to_string(),
        ]);
        if !clone_out.success() {
            return Err(StepError::Execution(format!(
                "`posts clone` failed:\nstderr: {}",
                clone_out.stderr
            )));
        }
        let edit_custom = Self::run_cli(&[
            "chipcutter".to_string(),
            "posts".to_string(),
            "edit".to_string(),
            custom_id.to_string(),
            "--coord-decimals".to_string(),
            format!("{custom_decimals}"),
            "--config-dir".to_string(),
            cfg_str.clone(),
            "--json".to_string(),
        ]);
        if !edit_custom.success() {
            return Err(StepError::Execution(format!(
                "`posts edit` on custom profile failed:\nstderr: {}",
                edit_custom.stderr
            )));
        }
        let list_before = Self::run_cli(&[
            "chipcutter".to_string(),
            "posts".to_string(),
            "list".to_string(),
            "--config-dir".to_string(),
            cfg_str.clone(),
            "--json".to_string(),
        ]);
        if !list_before.success() {
            return Err(StepError::Execution(format!(
                "`posts list --json` failed:\nstderr: {}",
                list_before.stderr
            )));
        }
        let profiles_before: Vec<PostProfileCliJson> = serde_json::from_str(&list_before.stdout)
            .map_err(|e| {
                StepError::Execution(format!(
                    "parse `posts list --json`: {e}\nstdout: {}",
                    list_before.stdout
                ))
            })?;
        let reloaded_custom = profiles_before
            .into_iter()
            .find(|p| p.profile.id == custom_id)
            .map(|mut p| {
                p.profile.is_builtin = p.is_builtin;
                p.profile
            });

        // 3. Delete custom profile and confirm it disappears from `posts list --json`
        let del_custom = Self::run_cli(&[
            "chipcutter".to_string(),
            "posts".to_string(),
            "delete".to_string(),
            custom_id.to_string(),
            "--config-dir".to_string(),
            cfg_str.clone(),
            "--json".to_string(),
        ]);
        if !del_custom.success() {
            return Err(StepError::Execution(format!(
                "`posts delete` on custom profile failed:\nstderr: {}",
                del_custom.stderr
            )));
        }
        let list_after = Self::run_cli(&[
            "chipcutter".to_string(),
            "posts".to_string(),
            "list".to_string(),
            "--config-dir".to_string(),
            cfg_str,
            "--json".to_string(),
        ]);
        let profiles_after: Vec<PostProfileCliJson> = serde_json::from_str(&list_after.stdout)
            .map_err(|e| {
                StepError::Execution(format!("parse `posts list --json` after del: {e}"))
            })?;
        let custom_deleted = !profiles_after.iter().any(|p| p.profile.id == custom_id);

        Ok(DriverPostGuardOutcome {
            save_builtin_err: classify_ro(&edit_bi, &builtin.id),
            delete_builtin_err: classify_ro(&del_bi, &builtin.id),
            shadow_clone_err: classify_ro(&shadow_bi, &builtin.id),
            reloaded_custom,
            custom_deleted,
        })
    }

    fn exercise_machine_profile_guards_and_clone(
        &mut self,
        builtin: &MachineDefinition,
        custom_id: &str,
        custom_name: &str,
        new_x_travel_mm: f64,
    ) -> Result<DriverMachineGuardOutcome, StepError> {
        let cfg_dir = self.alloc_workspace("bdd_cli_machine_guard")?;
        let cfg_str = cfg_dir.to_string_lossy().into_owned();

        let classify_ro = |out: &CliRunOutput, id: &str| -> Option<String> {
            if out.success() {
                return None;
            }
            let txt = format!("{}\n{}", out.stdout, out.stderr);
            let low = txt.to_ascii_lowercase();
            if low.contains("built-in") || low.contains("read-only") || low.contains("readonly") {
                Some(format!("BuiltInReadOnly:{id}"))
            } else {
                Some(format!("Unexpected:{txt}"))
            }
        };

        let edit_bi = Self::run_cli(&[
            "chipcutter".to_string(),
            "machines".to_string(),
            "edit".to_string(),
            builtin.id.clone(),
            "--travel-x".to_string(),
            format!("{new_x_travel_mm}"),
            "--config-dir".to_string(),
            cfg_str.clone(),
        ]);
        let del_bi = Self::run_cli(&[
            "chipcutter".to_string(),
            "machines".to_string(),
            "delete".to_string(),
            builtin.id.clone(),
            "--config-dir".to_string(),
            cfg_str.clone(),
        ]);
        let shadow_bi = Self::run_cli(&[
            "chipcutter".to_string(),
            "machines".to_string(),
            "clone".to_string(),
            builtin.id.clone(),
            builtin.id.clone(),
            "--name".to_string(),
            "Shadow Machine".to_string(),
            "--config-dir".to_string(),
            cfg_str.clone(),
        ]);

        let clone_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "machines".to_string(),
            "clone".to_string(),
            builtin.id.clone(),
            custom_id.to_string(),
            "--name".to_string(),
            custom_name.to_string(),
            "--config-dir".to_string(),
            cfg_str.clone(),
            "--json".to_string(),
        ]);
        if !clone_out.success() {
            return Err(StepError::Execution(format!(
                "`machines clone` failed:\nstderr: {}",
                clone_out.stderr
            )));
        }
        let edit_custom = Self::run_cli(&[
            "chipcutter".to_string(),
            "machines".to_string(),
            "edit".to_string(),
            custom_id.to_string(),
            "--travel-x".to_string(),
            format!("{new_x_travel_mm}"),
            "--config-dir".to_string(),
            cfg_str.clone(),
            "--json".to_string(),
        ]);
        if !edit_custom.success() {
            return Err(StepError::Execution(format!(
                "`machines edit` failed:\nstderr: {}",
                edit_custom.stderr
            )));
        }
        let list_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "machines".to_string(),
            "list".to_string(),
            "--config-dir".to_string(),
            cfg_str,
            "--json".to_string(),
        ]);
        if !list_out.success() {
            return Err(StepError::Execution(format!(
                "`machines list --json` failed:\nstderr: {}",
                list_out.stderr
            )));
        }
        let machines: Vec<MachineCliJson> =
            serde_json::from_str(&list_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `machines list --json`: {e}\nstdout: {}",
                    list_out.stdout
                ))
            })?;
        let builtin_still_readonly = machines
            .iter()
            .any(|m| m.machine.id == builtin.id && m.is_builtin);
        let reloaded_custom = machines
            .into_iter()
            .find(|m| m.machine.id == custom_id)
            .map(|mut m| {
                m.machine.is_builtin = m.is_builtin;
                m.machine
            });

        Ok(DriverMachineGuardOutcome {
            save_builtin_err: classify_ro(&edit_bi, &builtin.id),
            delete_builtin_err: classify_ro(&del_bi, &builtin.id),
            shadow_clone_err: classify_ro(&shadow_bi, &builtin.id),
            reloaded_custom,
            builtin_still_readonly,
        })
    }

    fn resolve_setup(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<ResolvedSetup, StepError> {
        if !project.models.is_empty() && model_bytes.is_none() {
            return Err(unsupported(
                DriverKind::Cli,
                "resolve_setup (missing model bytes for 3D project)",
            ));
        }
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_setup_inspect", project, model_bytes)?;
        let setup_id = project
            .setups
            .get(setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "setup".to_string(),
            "inspect".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id,
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`chipcutter setup inspect --json` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let parsed: SetupInspectCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `setup inspect --json`: {e}\nstdout: {}",
                out.stdout
            ))
        })?;
        let v3 = |a: [f64; 3]| DVec3::new(a[0], a[1], a[2]);
        let stock_aabb = Aabb3::new(v3(parsed.stock_aabb_wcs.min), v3(parsed.stock_aabb_wcs.max));
        let model_aabb = Aabb3::new(v3(parsed.model_aabb_wcs.min), v3(parsed.model_aabb_wcs.max));
        let rotary = parsed.rotary_envelope.map(|r| ResolvedRotaryConfig {
            mode: r.mode,
            axis: r.axis,
            direction: r.direction,
            axis_letter: r.axis_letter,
            center_wcs: v3(r.center_wcs),
            stock_u_min: r.stock_u_min_mm,
            stock_u_max: r.stock_u_max_mm,
            stock_outer_radius_mm: r.stock_outer_radius_mm,
            clearance_radius_mm: r.clearance_radius_mm,
            chuck_end_positive: r.chuck_end_positive,
            chuck_u_min: r.chuck_u_min_mm,
            chuck_u_max: r.chuck_u_max_mm,
            chuck_radius_mm: r.chuck_radius_mm,
            unwind_mode: r.unwind_mode,
        });
        let stock = if let Some(cyl) = parsed.stock_cylinder {
            ResolvedStockGeometry::Cylinder {
                axis: cyl.axis,
                center_wcs: v3(cyl.center_wcs),
                radius_mm: cyl.radius_mm,
                min_axial_mm: cyl.min_axial_mm,
                max_axial_mm: cyl.max_axial_mm,
                aabb_wcs: stock_aabb,
            }
        } else if let Some(ref rot) = rotary {
            let axis = match rot.axis {
                RotaryAxisKind::XAxis => StockAxis::X,
                RotaryAxisKind::YAxis => StockAxis::Y,
                RotaryAxisKind::ZAxis => StockAxis::Z,
            };
            ResolvedStockGeometry::Cylinder {
                axis,
                center_wcs: stock_aabb.center(),
                radius_mm: rot.stock_outer_radius_mm,
                min_axial_mm: rot.stock_u_min,
                max_axial_mm: rot.stock_u_max,
                aabb_wcs: stock_aabb,
            }
        } else {
            ResolvedStockGeometry::Box {
                aabb_wcs: stock_aabb,
            }
        };

        let fixture_plate_wcs_shift_xy_mm = if let Some(ref datum) = parsed.probed_pin_datum
            && datum.wcs_anchored_to_pin
        {
            DVec2::new(stock_aabb.center().x, stock_aabb.center().y)
        } else {
            DVec2::ZERO
        };

        Ok(ResolvedSetup {
            frame: RigidFrame3 {
                origin_mm: v3(parsed.wcs_frame.origin_world_mm),
                x_axis: v3(parsed.wcs_frame.x_axis),
                y_axis: v3(parsed.wcs_frame.y_axis),
                z_axis: v3(parsed.wcs_frame.z_axis),
            },
            model_aabb_wcs: model_aabb,
            stock,
            rotary,
            clearance_z_wcs: parsed.clearance_z_wcs,
            retract_z_wcs: parsed.retract_z_wcs,
            fixture_plate_wcs_shift_xy_mm,
            probed_pin_datum: parsed.probed_pin_datum,
        })
    }

    fn author_parametric_sketch(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_param_sketch", project, None)?;
        let p_str = proj_path.to_string_lossy().into_owned();

        let cr_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "sketch".to_string(),
            "create".to_string(),
            p_str.clone(),
            "--name".to_string(),
            spec.sketch_name.clone(),
            "--id".to_string(),
            spec.sketch_id.clone(),
            "--setup".to_string(),
            spec.setup_id.clone(),
            "--json".to_string(),
        ]);
        if !cr_out.success() {
            return Err(StepError::Execution(format!(
                "`sketch create` failed:\nstderr: {}",
                cr_out.stderr
            )));
        }

        let rect_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "sketch".to_string(),
            "add-rect".to_string(),
            p_str.clone(),
            "--sketch".to_string(),
            spec.sketch_id.clone(),
            "--id".to_string(),
            spec.rect_entity_id.clone(),
            "--name".to_string(),
            "Stock-Linked Perimeter".to_string(),
            "--sub-layer".to_string(),
            "PERIMETER".to_string(),
            "--anchor".to_string(),
            "center".to_string(),
            "--x".to_string(),
            "stock_x / 2".to_string(),
            "--y".to_string(),
            "stock_y / 2".to_string(),
            "--width".to_string(),
            format!("stock_x - {}", spec.margin_mm),
            "--height".to_string(),
            format!("stock_y - {}", spec.margin_mm),
            "--corner-radius".to_string(),
            format!("{}", spec.corner_radius_mm),
            "--json".to_string(),
        ]);
        if !rect_out.success() {
            return Err(StepError::Execution(format!(
                "`sketch add-rect` failed:\nstderr: {}",
                rect_out.stderr
            )));
        }

        let bc_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "sketch".to_string(),
            "add-bolt-circle".to_string(),
            p_str.clone(),
            "--sketch".to_string(),
            spec.sketch_id.clone(),
            "--id".to_string(),
            spec.pattern_entity_id.clone(),
            "--name".to_string(),
            "Bolt Circle".to_string(),
            "--sub-layer".to_string(),
            "HOLES".to_string(),
            "--x".to_string(),
            "stock_x / 2".to_string(),
            "--y".to_string(),
            "stock_y / 2".to_string(),
            "--bcd".to_string(),
            format!("{}", spec.bolt_circle_dia_mm),
            "--hole-diameter".to_string(),
            format!("{}", spec.hole_dia_mm),
            "--count".to_string(),
            format!("{}", spec.hole_count),
            "--start-angle".to_string(),
            format!("{}", spec.start_angle_deg),
            "--json".to_string(),
        ]);
        if !bc_out.success() {
            return Err(StepError::Execution(format!(
                "`sketch add-bolt-circle` failed:\nstderr: {}",
                bc_out.stderr
            )));
        }

        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload parametric sketch project: {e}")))?;
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(None);
        }
        *project = reloaded;
        Ok(())
    }

    fn set_sketch_entity_construction(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_sketch_constr", project, None)?;
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "sketch".to_string(),
            "set-construction".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--sketch".to_string(),
            sketch_id.to_string(),
            "--entity".to_string(),
            entity_id.to_string(),
            "--value".to_string(),
            if is_construction { "true" } else { "false" }.to_string(),
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`sketch set-construction` failed:\nstderr: {}",
                out.stderr
            )));
        }
        let mut reloaded = ProjectDocument::load_from_path(&proj_path).map_err(|e| {
            StepError::Execution(format!("reload construction sketch project: {e}"))
        })?;
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(None);
        }
        *project = reloaded;
        Ok(())
    }

    fn extract_sketch_features(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        sketch_id: &str,
        _region_id: &str,
    ) -> Result<Result<(), CamError>, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_sketch_extract", project, model_bytes)?;
        let setup_id = project
            .setups
            .get(setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "sketch".to_string(),
            "extract-features".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--sketch".to_string(),
            sketch_id.to_string(),
            "--setup".to_string(),
            setup_id,
            "--json".to_string(),
        ]);
        if out.success() {
            return Ok(Ok(()));
        }
        if let Ok(mis) = serde_json::from_str::<SketchExtractMisalignedCliJson>(&out.stdout)
            && !mis.aligned
            && mis.error_kind == "sketch_not_aligned_with_setup_z"
        {
            return Ok(Err(CamError::SketchNotAlignedWithSetupZ {
                sketch_name: sketch_id.to_string(),
                cos_z: mis.cos_z,
            }));
        }
        Err(StepError::Execution(format!(
            "`sketch extract-features` failed unexpectedly (exit {}):\nstdout: {}\nstderr: {}",
            out.exit_code, out.stdout, out.stderr
        )))
    }

    fn add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_sketch_text", project, None)?;
        let font_arg = match &spec.font {
            SketchFontSource::BuiltinSansBold => "outline".to_string(),
            SketchFontSource::Hershey { font } => hershey_cli_name(*font).to_string(),
            SketchFontSource::CustomFile { path, .. } => format!("@{path}"),
        };
        let h_align = match spec.h_align {
            TextHAlign::Left => "left",
            TextHAlign::Center => "center",
            TextHAlign::Right => "right",
        };
        let v_align = match spec.v_align {
            TextVAlign::Baseline => "baseline",
            TextVAlign::Middle => "middle",
            TextVAlign::Top => "top",
        };
        let out = Self::run_cli(&[
            "chipcutter".to_string(),
            "sketch".to_string(),
            "add-text".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--sketch".to_string(),
            sketch_id.to_string(),
            "--text".to_string(),
            spec.content.clone(),
            "--font".to_string(),
            font_arg,
            "--height".to_string(),
            format!("{}", spec.cap_height.value_mm),
            "--x".to_string(),
            format!("{}", spec.x.value_mm),
            "--y".to_string(),
            format!("{}", spec.y.value_mm),
            "--h-align".to_string(),
            h_align.to_string(),
            "--v-align".to_string(),
            v_align.to_string(),
            "--json".to_string(),
        ]);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`sketch add-text` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload typography project: {e}")))?;
        let mut strokes = Vec::new();
        for sk in &mut reloaded.sketches {
            sk.rebuild_regions(None);
            if sk.id == sketch_id
                && let Some(last) = sk.entities.last()
                && let chip_sketch::SketchEntity::Text(ts) = &last.entity
            {
                strokes = ts.evaluate_polylines(None);
            }
        }
        *project = reloaded;
        Ok(strokes)
    }

    fn link_shared_keepout(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        keepout_id: &str,
        op_ids: &[String],
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_keepout_link", project, model_bytes)?;
        let setup_id = project
            .setups
            .get(setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

        for op_id in op_ids {
            let out = Self::run_cli(&[
                "chipcutter".to_string(),
                "keepout".to_string(),
                "link".to_string(),
                proj_path.to_string_lossy().into_owned(),
                "--id".to_string(),
                keepout_id.to_string(),
                "--op".to_string(),
                op_id.clone(),
                "--setup".to_string(),
                setup_id.clone(),
                "--json".to_string(),
            ]);
            if !out.success() {
                return Err(StepError::Execution(format!(
                    "`keepout link` failed for op '{op_id}' (exit {}):\nstdout: {}\nstderr: {}",
                    out.exit_code, out.stdout, out.stderr
                )));
            }
        }
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload project after keepout link: {e}")))?;
        *project = reloaded;
        Ok(())
    }

    fn add_fixture_plate_with_hardware(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        req: &DriverFixturePlateRequest,
    ) -> Result<DriverFixturePlateSummary, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_fixture_plate", project, model_bytes)?;
        let setup_id = project
            .setups
            .get(setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let preset_arg = plate_preset_cli_arg(req.preset);

        let add_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "workholding".to_string(),
            "add-plate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--preset".to_string(),
            preset_arg.to_string(),
            "--setup".to_string(),
            setup_id.clone(),
            "--json".to_string(),
        ]);
        if !add_out.success() {
            return Err(StepError::Execution(format!(
                "`workholding add-plate` failed (exit {}):\nstdout: {}\nstderr: {}",
                add_out.exit_code, add_out.stdout, add_out.stderr
            )));
        }
        let added: AddPlateCliJson = serde_json::from_str(&add_out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `workholding add-plate --json`: {e}\nstdout: {}",
                add_out.stdout
            ))
        })?;
        let plate_id = added.fixture_id;

        let invalid_pin_rejected = if let Some(bad_grid) = req.invalid_pin_grid {
            let bad_out = Self::run_cli(&[
                "chipcutter".to_string(),
                "workholding".to_string(),
                "add-pin".to_string(),
                proj_path.to_string_lossy().into_owned(),
                "--fixture".to_string(),
                plate_id.clone(),
                "--grid".to_string(),
                format!("{},{}", bad_grid.col, bad_grid.row),
                "--setup".to_string(),
                setup_id.clone(),
                "--json".to_string(),
            ]);
            !bad_out.success()
        } else {
            false
        };

        let invalid_clamp_rejected = if let Some(bad_grid) = req.invalid_clamp_grid {
            let bad_out = Self::run_cli(&[
                "chipcutter".to_string(),
                "workholding".to_string(),
                "add-plate-clamp".to_string(),
                proj_path.to_string_lossy().into_owned(),
                "--fixture".to_string(),
                plate_id.clone(),
                "--grid".to_string(),
                format!("{},{}", bad_grid.col, bad_grid.row),
                "--setup".to_string(),
                setup_id.clone(),
                "--json".to_string(),
            ]);
            !bad_out.success()
        } else {
            false
        };

        for pin in &req.pins {
            let mut args = vec![
                "chipcutter".to_string(),
                "workholding".to_string(),
                "add-pin".to_string(),
                proj_path.to_string_lossy().into_owned(),
                "--fixture".to_string(),
                plate_id.clone(),
                "--grid".to_string(),
                format!("{},{}", pin.grid.col, pin.grid.row),
                "--diameter".to_string(),
                format!("{}", pin.diameter.value_mm),
                "--protrusion".to_string(),
                format!("{}", pin.protrusion.value_mm),
                "--name".to_string(),
                pin.name.clone(),
                "--setup".to_string(),
                setup_id.clone(),
                "--json".to_string(),
            ];
            if pin.is_reference_datum {
                args.push("--reference-datum".to_string());
            }
            if req.snap_to_nearest_valid {
                args.push("--snap".to_string());
            }
            let out = Self::run_cli(&args);
            if !out.success() {
                return Err(StepError::Execution(format!(
                    "`workholding add-pin` failed for '{}' (exit {}):\nstdout: {}\nstderr: {}",
                    pin.name, out.exit_code, out.stdout, out.stderr
                )));
            }
        }

        for clamp in &req.clamps {
            let mut args = vec![
                "chipcutter".to_string(),
                "workholding".to_string(),
                "add-plate-clamp".to_string(),
                proj_path.to_string_lossy().into_owned(),
                "--fixture".to_string(),
                plate_id.clone(),
                "--grid".to_string(),
                format!("{},{}", clamp.bolt_grid.col, clamp.bolt_grid.row),
                "--yaw".to_string(),
                format!("{}", clamp.yaw_deg),
                "--strap".to_string(),
                format!(
                    "{}x{}x{}",
                    clamp.strap_length.value_mm,
                    clamp.strap_width.value_mm,
                    clamp.strap_height.value_mm
                ),
                "--nose".to_string(),
                format!("{}", clamp.nose_overhang.value_mm),
                "--name".to_string(),
                clamp.name.clone(),
                "--setup".to_string(),
                setup_id.clone(),
                "--json".to_string(),
            ];
            if req.snap_to_nearest_valid {
                args.push("--snap".to_string());
            }
            let out = Self::run_cli(&args);
            if !out.success() {
                return Err(StepError::Execution(format!(
                    "`workholding add-plate-clamp` failed for '{}' (exit {}):\nstdout: {}\nstderr: {}",
                    clamp.name, out.exit_code, out.stdout, out.stderr
                )));
            }
        }

        let val_out = Self::run_cli(&[
            "chipcutter".to_string(),
            "validate".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--json".to_string(),
        ]);
        let val_json: ValidateReportCliJson =
            serde_json::from_str(&val_out.stdout).map_err(|e| {
                StepError::Execution(format!(
                    "parse `validate --json` after fixture plate: {e}\nstdout: {}\nstderr: {}",
                    val_out.stdout, val_out.stderr
                ))
            })?;

        let reloaded = ProjectDocument::load_from_path(&proj_path).map_err(|e| {
            StepError::Execution(format!("reload project after fixture plate: {e}"))
        })?;
        let f_idx = reloaded.setups[setup_idx]
            .fixtures
            .iter()
            .position(|f| f.id == plate_id)
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "fixture plate '{plate_id}' missing from reloaded project"
                ))
            })?;
        *project = reloaded;
        build_fixture_plate_summary(
            project,
            setup_idx,
            f_idx,
            invalid_pin_rejected,
            invalid_clamp_rejected,
            ProjectValidationReport {
                diagnostics: val_json.diagnostics,
            },
        )
    }

    fn set_probed_pin_wcs(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        anchor_to_pin: Option<(&str, &str, PinWcsZDatum)>,
        emit_probe_datum_macro: bool,
    ) -> Result<DriverProbedPinDatum, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_probed_wcs", project, model_bytes)?;
        let setup_id = project
            .setups
            .get(setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

        let mut args = vec![
            "chipcutter".to_string(),
            "setup".to_string(),
            "set-wcs".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id.clone(),
            "--emit-probe-macro".to_string(),
            if emit_probe_datum_macro {
                "true".to_string()
            } else {
                "false".to_string()
            },
            "--json".to_string(),
        ];
        if let Some((fixture_id, pin_id, z_datum)) = anchor_to_pin {
            args.extend([
                "--origin".to_string(),
                "fixture-pin".to_string(),
                "--fixture".to_string(),
                fixture_id.to_string(),
                "--pin".to_string(),
                pin_id.to_string(),
                "--z-datum".to_string(),
                pin_z_datum_cli_arg(z_datum).to_string(),
            ]);
        }
        let set_out = Self::run_cli(&args);
        if !set_out.success() {
            return Err(StepError::Execution(format!(
                "`setup set-wcs` failed (exit {}):\nstdout: {}\nstderr: {}",
                set_out.exit_code, set_out.stdout, set_out.stderr
            )));
        }

        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload project after set-wcs: {e}")))?;
        *project = reloaded;

        let resolved = self.resolve_setup(project, setup_idx, cad_doc, model_bytes)?;
        let datum = resolved.probed_pin_datum.clone().ok_or_else(|| {
            StepError::Assertion(
                "`setup inspect --json` missing probed_pin_datum summary".to_string(),
            )
        })?;
        Ok(DriverProbedPinDatum {
            resolved_setup: resolved,
            datum,
            emit_probe_datum_macro: project.setups[setup_idx].emit_probe_datum_macro,
        })
    }

    fn run_fixture_plate_flip_wizard(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        _cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        config: &FixturePlateWorkflowConfig,
    ) -> Result<DriverPlateFlipOutcome, StepError> {
        let (_dir, proj_path) =
            self.write_project_and_optional_model("bdd_cli_plate_flip", project, model_bytes)?;
        let setup_id = project
            .setups
            .get(setup_idx)
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

        let axis_str = match config.flip_axis {
            FlipAxis::XAxis => "x",
            FlipAxis::YAxis => "y",
        };
        let pin_count_str = match config.pin_count {
            FlipJigPinCount::TwoOnAxis => "2",
            FlipJigPinCount::FourSymmetric => "4",
        };
        let bool_str = |b: bool| if b { "true" } else { "false" }.to_string();

        let args = vec![
            "chipcutter".to_string(),
            "workholding".to_string(),
            "plate-flip-wizard".to_string(),
            proj_path.to_string_lossy().into_owned(),
            "--setup".to_string(),
            setup_id,
            "--preset".to_string(),
            plate_preset_cli_arg(config.plate_preset).to_string(),
            "--flip-axis".to_string(),
            axis_str.to_string(),
            "--pin-count".to_string(),
            pin_count_str.to_string(),
            "--pin-dia".to_string(),
            format!("{}", config.pin_diameter_mm),
            "--pin-protrusion".to_string(),
            format!("{}", config.pin_protrusion_mm),
            "--pin-depth".to_string(),
            format!("{}", config.pin_bore_depth_mm),
            "--clamp-count".to_string(),
            format!("{}", config.clamp_count),
            "--include-vise-prep".to_string(),
            bool_str(config.include_vise_prep_setup),
            "--probed-pin-wcs".to_string(),
            bool_str(config.anchor_wcs_to_reference_pin),
            "--z-datum".to_string(),
            pin_z_datum_cli_arg(config.z_datum).to_string(),
            "--localized-facing".to_string(),
            bool_str(config.include_localized_facing),
            "--perimeter-tabs".to_string(),
            bool_str(config.include_perimeter_tabs),
            "--emit-probe-macro".to_string(),
            bool_str(config.emit_probe_datum_macro),
            "--json".to_string(),
        ];
        let out = Self::run_cli(&args);
        if !out.success() {
            return Err(StepError::Execution(format!(
                "`workholding plate-flip-wizard` failed (exit {}):\nstdout: {}\nstderr: {}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let parsed: PlateFlipWizardCliJson = serde_json::from_str(&out.stdout).map_err(|e| {
            StepError::Execution(format!(
                "parse `workholding plate-flip-wizard --json`: {e}\nstdout: {}",
                out.stdout
            ))
        })?;
        let reloaded = ProjectDocument::load_from_path(&proj_path).map_err(|e| {
            StepError::Execution(format!("reload project after plate-flip-wizard: {e}"))
        })?;
        *project = reloaded;

        let to_coords = |v: Vec<[i32; 2]>| -> Vec<GridCoord> {
            v.into_iter().map(|[c, r]| GridCoord::new(c, r)).collect()
        };

        Ok(DriverPlateFlipOutcome {
            preset: parsed.preset,
            grid_pitch_mm: parsed.grid_pitch_mm,
            pin_spacing_mm: parsed.pin_spacing_mm,
            max_flip_alignment_error_mm: parsed.max_flip_alignment_error_mm,
            pin_grid_coords: to_coords(parsed.pin_grid_coords),
            setup2_pin_grid_coords: to_coords(parsed.setup2_pin_grid_coords),
            clamp_grid_coords: to_coords(parsed.clamp_grid_coords),
            vise_prep_setup_idx: parsed.vise_prep_setup_idx,
            setup1_idx: parsed.setup1_idx,
            setup2_idx: parsed.setup2_idx,
            probed_pin_wcs: parsed.probed_pin_wcs,
            emit_probe_macro: parsed.emit_probe_macro,
        })
    }
}

fn plate_preset_cli_arg(preset: FixturePlatePreset) -> &'static str {
    match preset {
        FixturePlatePreset::SmwMetric20mm => "smw-20mm",
        FixturePlatePreset::SmwCarveraAir20mm => "smw-carvera-air-20mm",
        FixturePlatePreset::SmwImperialHalfInch => "smw-half-inch",
        FixturePlatePreset::SmwImperialOneInch => "smw-1in",
        FixturePlatePreset::SmwMicro10mm => "smw-10mm",
        FixturePlatePreset::Custom => "custom",
    }
}

fn pin_z_datum_cli_arg(z: PinWcsZDatum) -> &'static str {
    match z {
        PinWcsZDatum::StockTop => "stock-top",
        PinWcsZDatum::PlateTop => "plate-top",
        PinWcsZDatum::PinTop => "pin-top",
        PinWcsZDatum::StockBottom => "stock-bottom",
    }
}

fn extract_svg_canvas_mm(svg_bytes: &[u8], dpi: f64) -> Option<DVec2> {
    let text = std::str::from_utf8(svg_bytes).ok()?;
    let w = extract_xml_attr_f64(text, "width")?;
    let h = extract_xml_attr_f64(text, "height")?;
    let scale = MM_PER_INCH / dpi;
    Some(DVec2::new(w * scale, h * scale))
}

fn extract_xml_attr_f64(xml: &str, attr: &str) -> Option<f64> {
    let pat = format!("{attr}=\"");
    let start = xml.find(&pat)? + pat.len();
    let end = xml[start..].find('"')?;
    xml[start..start + end].trim().parse::<f64>().ok()
}
