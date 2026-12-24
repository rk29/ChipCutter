use chip_math::{Aabb3, ArcPolyline2D, ArcSegment2D, DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::cl_data::{ArcDir, ArcPlane, ClEvent, DrillCycleKind, MotionRole};

/// Default assumed rapid traverse rate (`mm/min`) for cycle-time estimation prior to machine-specific M4 simulation.
pub const DEFAULT_RAPID_RATE_MM_MIN: f64 = 4_000.0;

/// Default assumed 4th-axis maximum rotary angular rate (`deg/min`) matching `MachineKinematicsConfig::default()`.
pub const DEFAULT_MAX_ROTARY_RATE_DEG_MIN: f64 = 3_600.0;

/// Exact 3D motion kinematics for a single span inside a [`GeneratedToolpath`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SegmentMotion3D {
    Rapid,
    Linear {
        feed_mm_min: f64,
        role: MotionRole,
    },
    Arc {
        plane: ArcPlane,
        dir: ArcDir,
        center_wcs: DVec3,
        radius_mm: f64,
        /// Total signed sweep angle in radians (`> 0` CCW, `< 0` CW in the plane's local `(u, v)` basis),
        /// including any multi-turn helical revolutions.
        signed_sweep_rad: f64,
        feed_mm_min: f64,
        role: MotionRole,
    },
}

/// Connected 3D geometric motion span in canonical `f64` Setup WCS millimeters (with optional
/// synchronized 4th-axis rotary angles in degrees).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ToolpathSegment3D {
    pub start_wcs: DVec3,
    pub end_wcs: DVec3,
    pub motion: SegmentMotion3D,
    #[serde(default)]
    pub start_rotary_deg: f64,
    #[serde(default)]
    pub end_rotary_deg: f64,
}

impl ToolpathSegment3D {
    /// Evaluates the interpolated 4th-axis rotary angle (`deg`) at normalized parameter `t ∈ [0, 1]`.
    #[inline]
    pub fn sample_rotary_deg(&self, t: f64) -> f64 {
        let u = t.clamp(0.0, 1.0);
        self.start_rotary_deg + (self.end_rotary_deg - self.start_rotary_deg) * u
    }

    /// Evaluates exact 3D WCS tool tip position at normalized parameter `t ∈ [0, 1]`.
    pub fn sample_point(&self, t: f64) -> DVec3 {
        let u = t.clamp(0.0, 1.0);
        match self.motion {
            SegmentMotion3D::Rapid | SegmentMotion3D::Linear { .. } => {
                self.start_wcs.lerp(self.end_wcs, u)
            }
            SegmentMotion3D::Arc {
                plane,
                center_wcs,
                radius_mm,
                signed_sweep_rad,
                ..
            } => {
                if radius_mm <= 1e-12 {
                    return self.start_wcs.lerp(self.end_wcs, u);
                }
                match plane {
                    ArcPlane::XY => {
                        let a0 = (self.start_wcs.y - center_wcs.y)
                            .atan2(self.start_wcs.x - center_wcs.x);
                        let theta = a0 + signed_sweep_rad * u;
                        let z = self.start_wcs.z + (self.end_wcs.z - self.start_wcs.z) * u;
                        DVec3::new(
                            center_wcs.x + radius_mm * theta.cos(),
                            center_wcs.y + radius_mm * theta.sin(),
                            z,
                        )
                    }
                    ArcPlane::XZ => {
                        let a0 = (self.start_wcs.z - center_wcs.z)
                            .atan2(self.start_wcs.x - center_wcs.x);
                        let theta = a0 + signed_sweep_rad * u;
                        let y = self.start_wcs.y + (self.end_wcs.y - self.start_wcs.y) * u;
                        DVec3::new(
                            center_wcs.x + radius_mm * theta.cos(),
                            y,
                            center_wcs.z + radius_mm * theta.sin(),
                        )
                    }
                    ArcPlane::YZ => {
                        let a0 = (self.start_wcs.z - center_wcs.z)
                            .atan2(self.start_wcs.y - center_wcs.y);
                        let theta = a0 + signed_sweep_rad * u;
                        let x = self.start_wcs.x + (self.end_wcs.x - self.start_wcs.x) * u;
                        DVec3::new(
                            x,
                            center_wcs.y + radius_mm * theta.cos(),
                            center_wcs.z + radius_mm * theta.sin(),
                        )
                    }
                }
            }
        }
    }

    /// Exact 3D path length in millimeters (including helical Z rise/drop).
    pub fn length_mm(&self) -> f64 {
        match self.motion {
            SegmentMotion3D::Rapid | SegmentMotion3D::Linear { .. } => {
                self.start_wcs.distance(self.end_wcs)
            }
            SegmentMotion3D::Arc {
                plane,
                radius_mm,
                signed_sweep_rad,
                ..
            } => {
                let planar_len = radius_mm * signed_sweep_rad.abs();
                let axial_delta = match plane {
                    ArcPlane::XY => self.end_wcs.z - self.start_wcs.z,
                    ArcPlane::XZ => self.end_wcs.y - self.start_wcs.y,
                    ArcPlane::YZ => self.end_wcs.x - self.start_wcs.x,
                };
                planar_len.hypot(axial_delta)
            }
        }
    }
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Visual 3D marker for a contour holding tab bridge (`08-ui-viewport.md`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TabMarker3D {
    pub center_wcs: DVec3,
    pub tangent_xy: DVec2,
    pub width_mm: f64,
    pub height_mm: f64,
    pub is_triangular: bool,
    pub contour_index: usize,
    pub s_norm: f64,
    /// `true` when this holding tab bridges two closely spaced adjacent nested contours.
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_shared_bridge: bool,
}

/// Summary statistics for a [`GeneratedToolpath`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ToolpathStats {
    pub cutting_distance_mm: f64,
    pub rapid_distance_mm: f64,
    pub est_cutting_time_sec: f64,
    pub est_rapid_time_sec: f64,
    pub total_est_time_sec: f64,
    pub pass_count: usize,
    pub linear_move_count: usize,
    pub arc_move_count: usize,
    pub drill_cycle_count: usize,
    pub bounds_wcs: Aabb3,
}

impl Default for ToolpathStats {
    fn default() -> Self {
        Self {
            cutting_distance_mm: 0.0,
            rapid_distance_mm: 0.0,
            est_cutting_time_sec: 0.0,
            est_rapid_time_sec: 0.0,
            total_est_time_sec: 0.0,
            pass_count: 0,
            linear_move_count: 0,
            arc_move_count: 0,
            drill_cycle_count: 0,
            bounds_wcs: Aabb3::EMPTY,
        }
    }
}

/// Optional Stage 1 Flat-Endmill area clearance sub-toolpath attached to a two-stage
/// V-Carve operation (`05-operations.md` §6B).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClearingSubToolpath {
    pub tool_id: chip_tools::ToolId,
    pub toolpath: GeneratedToolpath,
}

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

fn is_zero_f64(v: &f64) -> bool {
    v.abs() <= 1e-12
}

/// Cached output of generating a single 2.5D CAM operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratedToolpath {
    pub op_id: String,
    pub events: Vec<ClEvent>,
    pub segments_wcs: Vec<ToolpathSegment3D>,
    pub stats: ToolpathStats,
    pub tab_markers_wcs: Vec<TabMarker3D>,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearing_stage: Option<Box<ClearingSubToolpath>>,
    /// Number of non-cutting rapid/link moves automatically lifted over 3D workholding fixtures.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub rapid_lifts_inserted: usize,
    /// Peak Setup WCS Z height (`mm`) reached by automatically lifted safe-rapid bridges (`0.0` if none).
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub max_lifted_z_wcs: f64,
}

fn compute_toolpath_stats(
    events: &[ClEvent],
    segments_wcs: &[ToolpathSegment3D],
    pass_count: usize,
    dwell_sec_override: Option<f64>,
    max_rotary_rate_deg_min: f64,
) -> ToolpathStats {
    let mut cutting_distance_mm = 0.0;
    let mut rapid_distance_mm = 0.0;
    let mut est_cutting_time_sec = dwell_sec_override.unwrap_or_else(|| {
        let mut dwell = 0.0;
        for ev in events {
            match *ev {
                ClEvent::Dwell { seconds } if seconds.is_finite() && seconds > 0.0 => {
                    dwell += seconds;
                }
                ClEvent::DrillCycle { dwell_sec, .. }
                    if dwell_sec.is_finite() && dwell_sec > 0.0 =>
                {
                    dwell += dwell_sec;
                }
                _ => {}
            }
        }
        dwell
    });
    let mut est_rapid_time_sec = 0.0;
    let mut bounds_wcs = Aabb3::EMPTY;

    let effective_rotary_rate =
        if max_rotary_rate_deg_min.is_finite() && max_rotary_rate_deg_min > 0.0 {
            max_rotary_rate_deg_min.max(60.0)
        } else {
            DEFAULT_MAX_ROTARY_RATE_DEG_MIN
        };
    let rot_rate_deg_s = effective_rotary_rate / 60.0;

    for seg in segments_wcs {
        bounds_wcs.extend_point(seg.start_wcs);
        bounds_wcs.extend_point(seg.end_wcs);
        if matches!(seg.motion, SegmentMotion3D::Arc { .. }) {
            for i in 1..=8 {
                bounds_wcs.extend_point(seg.sample_point(f64::from(i) / 8.0));
            }
        }
        let len = seg.length_mm();
        let d_deg = (seg.end_rotary_deg - seg.start_rotary_deg).abs();
        match seg.motion {
            SegmentMotion3D::Rapid => {
                let dt_linear = (len / DEFAULT_RAPID_RATE_MM_MIN) * 60.0;
                if d_deg > 1e-6 {
                    let dt_rotary = d_deg / rot_rate_deg_s;
                    let r_eff = (0.5 * (seg.start_wcs.z.abs() + seg.end_wcs.z.abs())).max(1.0);
                    let s_arc = r_eff * d_deg.to_radians();
                    let s_comb = len.hypot(s_arc);
                    rapid_distance_mm += s_comb;
                    est_rapid_time_sec += dt_linear.max(dt_rotary);
                } else {
                    rapid_distance_mm += len;
                    est_rapid_time_sec += dt_linear;
                }
            }
            SegmentMotion3D::Linear { feed_mm_min, .. }
            | SegmentMotion3D::Arc { feed_mm_min, .. } => {
                if d_deg > 1e-6 {
                    let dt_rotary = d_deg / rot_rate_deg_s;
                    let r_eff = (0.5 * (seg.start_wcs.z.abs() + seg.end_wcs.z.abs())).max(1.0);
                    let s_arc = r_eff * d_deg.to_radians();
                    let s_comb = len.hypot(s_arc);
                    let dt_surface = if feed_mm_min > 1e-6 {
                        (s_comb / feed_mm_min) * 60.0
                    } else {
                        0.0
                    };
                    cutting_distance_mm += s_comb;
                    est_cutting_time_sec += dt_surface.max(dt_rotary);
                } else {
                    cutting_distance_mm += len;
                    if feed_mm_min > 1e-6 {
                        est_cutting_time_sec += (len / feed_mm_min) * 60.0;
                    }
                }
            }
        }
    }

    let mut linear_move_count = 0usize;
    let mut arc_move_count = 0usize;
    let mut drill_cycle_count = 0usize;
    for ev in events {
        match ev {
            ClEvent::LinearMove { .. } | ClEvent::RotaryLinearMove { .. } => {
                linear_move_count += 1;
            }
            ClEvent::ArcMove { .. } => arc_move_count += 1,
            ClEvent::DrillCycle { .. } => drill_cycle_count += 1,
            _ => {}
        }
    }

    let total_est_time_sec = est_cutting_time_sec + est_rapid_time_sec;
    ToolpathStats {
        cutting_distance_mm,
        rapid_distance_mm,
        est_cutting_time_sec,
        est_rapid_time_sec,
        total_est_time_sec,
        pass_count,
        linear_move_count,
        arc_move_count,
        drill_cycle_count,
        bounds_wcs,
    }
}

impl GeneratedToolpath {
    /// Recomputes [`ToolpathStats`] and updates `OperationStart.est_time_sec` from `self.events`
    /// and `self.segments_wcs` using [`DEFAULT_MAX_ROTARY_RATE_DEG_MIN`].
    pub fn recompute_stats(&mut self) {
        self.recompute_stats_with_rotary_rate(DEFAULT_MAX_ROTARY_RATE_DEG_MIN);
    }

    /// Recomputes [`ToolpathStats`] and updates `OperationStart.est_time_sec` from `self.events`
    /// and `self.segments_wcs`, applying machine-specific `max_rotary_rate_deg_min` (`deg/min`)
    /// and rotary workpiece-surface arc travel for parity with `chip-sim`.
    pub fn recompute_stats_with_rotary_rate(&mut self, max_rotary_rate_deg_min: f64) {
        let stats = compute_toolpath_stats(
            &self.events,
            &self.segments_wcs,
            self.stats.pass_count,
            None,
            max_rotary_rate_deg_min,
        );
        for ev in &mut self.events {
            if let ClEvent::OperationStart { est_time_sec, .. } = ev {
                *est_time_sec = stats.total_est_time_sec;
            }
        }
        self.stats = stats;
    }
}

/// Planar or helical `G17` XY circular arc specification passed to [`ToolpathBuilder::arc_xy_to`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XyArcMove {
    pub end_wcs: DVec3,
    pub center_xy: DVec2,
    pub radius_mm: f64,
    pub ccw: bool,
    pub turns: u32,
    pub feed_mm_min: f64,
    pub role: MotionRole,
}

/// Vertical `G18` (`XZ`) or `G19` (`YZ`) circular arc specification passed to [`ToolpathBuilder::arc_vertical_plane_to`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalArcMove {
    pub plane: ArcPlane,
    pub end_wcs: DVec3,
    pub center_wcs: DVec3,
    pub radius_mm: f64,
    pub signed_sweep_rad: f64,
    pub feed_mm_min: f64,
    pub role: MotionRole,
}

/// Parameters describing a canned or expanded drilling cycle (`G81`/`G82`/`G83`/`G73`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DrillCycleSpec {
    pub kind: DrillCycleKind,
    pub bottom_wcs: DVec3,
    pub r_plane_z_wcs: f64,
    pub clear_z_wcs: f64,
    pub peck_q_mm: f64,
    pub decreasing_factor: Option<f64>,
    pub min_peck_mm: f64,
    pub chip_break_retract_mm: f64,
    pub dwell_sec: f64,
    pub feed_mm_min: f64,
}

/// Stateful builder that emits synchronized [`ClEvent`]s and exact [`ToolpathSegment3D`] spans
/// while guarding against `NaN`/`Inf`, zero-length segments, and zero-radius arcs.
pub struct ToolpathBuilder {
    op_id: String,
    current_wcs: Option<DVec3>,
    current_rotary_deg: f64,
    pub events: Vec<ClEvent>,
    pub segments_wcs: Vec<ToolpathSegment3D>,
    pub tab_markers_wcs: Vec<TabMarker3D>,
    pub warnings: Vec<String>,
    pub clearing_stage: Option<Box<ClearingSubToolpath>>,
    pub pass_count: usize,
    dwell_total_sec: f64,
    max_rotary_rate_deg_min: f64,
}

impl ToolpathBuilder {
    pub fn new(op_id: impl Into<String>) -> Self {
        Self {
            op_id: op_id.into(),
            current_wcs: None,
            current_rotary_deg: 0.0,
            events: Vec::new(),
            segments_wcs: Vec::new(),
            tab_markers_wcs: Vec::new(),
            warnings: Vec::new(),
            clearing_stage: None,
            pass_count: 0,
            dwell_total_sec: 0.0,
            max_rotary_rate_deg_min: DEFAULT_MAX_ROTARY_RATE_DEG_MIN,
        }
    }

    /// Configures the machine's maximum 4th-axis rotary angular rate (`deg/min`) used for
    /// rotary cycle-time estimation in [`ToolpathBuilder::finish`].
    #[must_use]
    pub fn with_max_rotary_rate_deg_min(mut self, rate_deg_min: f64) -> Self {
        if rate_deg_min.is_finite() && rate_deg_min > 0.0 {
            self.max_rotary_rate_deg_min = rate_deg_min.max(60.0);
        }
        self
    }

    #[inline]
    pub fn current_pos(&self) -> Option<DVec3> {
        self.current_wcs
    }

    #[inline]
    pub fn current_rotary_deg(&self) -> f64 {
        self.current_rotary_deg
    }

    pub fn push_event(&mut self, event: ClEvent) {
        if let ClEvent::Dwell { seconds } = event
            && seconds.is_finite()
            && seconds > 0.0
        {
            self.dwell_total_sec += seconds;
        }
        self.events.push(event);
    }

    pub fn rapid_to(&mut self, target_wcs: DVec3) {
        if !is_finite_vec3(target_wcs) {
            return;
        }
        if let Some(prev) = self.current_wcs {
            if prev.distance(target_wcs) <= 1e-7 {
                return;
            }
            self.segments_wcs.push(ToolpathSegment3D {
                start_wcs: prev,
                end_wcs: target_wcs,
                motion: SegmentMotion3D::Rapid,
                start_rotary_deg: self.current_rotary_deg,
                end_rotary_deg: self.current_rotary_deg,
            });
        }
        self.current_wcs = Some(target_wcs);
        self.events.push(ClEvent::RapidMove {
            end_wcs: target_wcs,
        });
    }

    pub fn linear_to(&mut self, target_wcs: DVec3, feed_mm_min: f64, role: MotionRole) {
        if !is_finite_vec3(target_wcs) || !feed_mm_min.is_finite() || feed_mm_min <= 1e-6 {
            return;
        }
        if let Some(prev) = self.current_wcs {
            if prev.distance(target_wcs) <= 1e-7 {
                return;
            }
            self.segments_wcs.push(ToolpathSegment3D {
                start_wcs: prev,
                end_wcs: target_wcs,
                motion: SegmentMotion3D::Linear { feed_mm_min, role },
                start_rotary_deg: self.current_rotary_deg,
                end_rotary_deg: self.current_rotary_deg,
            });
        }
        self.current_wcs = Some(target_wcs);
        self.events.push(ClEvent::LinearMove {
            end_wcs: target_wcs,
            feed_mm_min,
            role,
        });
    }

    /// Emits a pure 4th-axis angular positioning move (`ClEvent::RotaryIndex`) at the current WCS XYZ.
    pub fn rotary_index_to(&mut self, angle_deg: f64, rapid: bool, feed_deg_min: Option<f64>) {
        if !angle_deg.is_finite() {
            return;
        }
        let prev_rot = self.current_rotary_deg;
        if let Some(cur) = self.current_wcs
            && (angle_deg - prev_rot).abs() > 1e-6
        {
            let motion = if rapid {
                SegmentMotion3D::Rapid
            } else {
                SegmentMotion3D::Linear {
                    feed_mm_min: feed_deg_min.unwrap_or(1_800.0).max(1.0),
                    role: MotionRole::LinkTransition,
                }
            };
            self.segments_wcs.push(ToolpathSegment3D {
                start_wcs: cur,
                end_wcs: cur,
                motion,
                start_rotary_deg: prev_rot,
                end_rotary_deg: angle_deg,
            });
        }
        self.current_rotary_deg = angle_deg;
        self.events.push(ClEvent::RotaryIndex {
            angle_deg,
            rapid,
            feed_deg_min,
        });
    }

    /// Emits a coordinated 4-axis rapid traverse (`ClEvent::RotaryRapidMove`).
    pub fn rotary_rapid_to(&mut self, target_wcs: DVec3, rotary_deg: f64) {
        if !is_finite_vec3(target_wcs) || !rotary_deg.is_finite() {
            return;
        }
        let prev_rot = self.current_rotary_deg;
        if let Some(prev) = self.current_wcs {
            if prev.distance(target_wcs) <= 1e-7 && (rotary_deg - prev_rot).abs() <= 1e-6 {
                return;
            }
            self.segments_wcs.push(ToolpathSegment3D {
                start_wcs: prev,
                end_wcs: target_wcs,
                motion: SegmentMotion3D::Rapid,
                start_rotary_deg: prev_rot,
                end_rotary_deg: rotary_deg,
            });
        }
        self.current_wcs = Some(target_wcs);
        self.current_rotary_deg = rotary_deg;
        self.events.push(ClEvent::RotaryRapidMove {
            end_wcs: target_wcs,
            rotary_deg,
        });
    }

    /// Emits a coordinated 4-axis linear + rotary cutting/linking move (`ClEvent::RotaryLinearMove`).
    pub fn rotary_linear_to(
        &mut self,
        target_wcs: DVec3,
        rotary_deg: f64,
        feed_mm_min: f64,
        effective_radius_mm: f64,
        role: MotionRole,
    ) {
        if !is_finite_vec3(target_wcs)
            || !rotary_deg.is_finite()
            || !feed_mm_min.is_finite()
            || feed_mm_min <= 1e-6
        {
            return;
        }
        let prev_rot = self.current_rotary_deg;
        if let Some(prev) = self.current_wcs {
            if prev.distance(target_wcs) <= 1e-7 && (rotary_deg - prev_rot).abs() <= 1e-6 {
                return;
            }
            self.segments_wcs.push(ToolpathSegment3D {
                start_wcs: prev,
                end_wcs: target_wcs,
                motion: SegmentMotion3D::Linear { feed_mm_min, role },
                start_rotary_deg: prev_rot,
                end_rotary_deg: rotary_deg,
            });
        }
        self.current_wcs = Some(target_wcs);
        self.current_rotary_deg = rotary_deg;
        self.events.push(ClEvent::RotaryLinearMove {
            end_wcs: target_wcs,
            rotary_deg,
            feed_mm_min,
            effective_radius_mm: effective_radius_mm.max(0.0),
            role,
        });
    }

    /// Emits a planar or helical XY arc (`G17` `G2`/`G3`) from `current_pos` to `arc.end_wcs` around `arc.center_xy`.
    pub fn arc_xy_to(&mut self, arc: XyArcMove) {
        self.arc_xy_to_checked(arc, true);
    }

    /// Emits an open (non-360°) planar or helical XY arc (`G17` `G2`/`G3`) that is guaranteed never
    /// to promote near-coincident endpoints into an implicit `360°` full circle.
    pub fn arc_xy_to_open(&mut self, arc: XyArcMove) {
        self.arc_xy_to_checked(arc, false);
    }

    /// Internal XY arc emitter with explicit full-circle promotion control plus micro-arc and
    /// huge-radius degeneration guards.
    pub fn arc_xy_to_checked(&mut self, arc: XyArcMove, allow_full_circle: bool) {
        const MAX_CL_ARC_RADIUS_MM: f64 = 5_000.0;
        const MIN_CL_ARC_CHORD_MM: f64 = 1e-3;
        const MIN_CL_ARC_SAGITTA_MM: f64 = 1e-6;
        const FULL_CIRCLE_ENDPOINT_EPS_MM: f64 = 1e-7;

        let Some(prev) = self.current_wcs else {
            return;
        };
        if !is_finite_vec3(arc.end_wcs)
            || !arc.center_xy.is_finite()
            || !arc.radius_mm.is_finite()
            || !arc.feed_mm_min.is_finite()
            || arc.feed_mm_min <= 1e-6
        {
            return;
        }
        if arc.radius_mm <= 1e-5 {
            self.linear_to(arc.end_wcs, arc.feed_mm_min, arc.role);
            return;
        }

        let start_xy = DVec2::new(prev.x, prev.y);
        let end_xy = DVec2::new(arc.end_wcs.x, arc.end_wcs.y);
        let r_start = start_xy.distance(arc.center_xy);
        let r_end = end_xy.distance(arc.center_xy);
        if r_start <= 1e-5 || r_end <= 1e-5 {
            self.linear_to(arc.end_wcs, arc.feed_mm_min, arc.role);
            return;
        }

        let chord_xy = start_xy.distance(end_xy);
        let a0 = (start_xy.y - arc.center_xy.y).atan2(start_xy.x - arc.center_xy.x);
        let a1 = (end_xy.y - arc.center_xy.y).atan2(end_xy.x - arc.center_xy.x);

        let raw_sweep = if arc.ccw {
            (a1 - a0).rem_euclid(std::f64::consts::TAU)
        } else {
            (a0 - a1).rem_euclid(std::f64::consts::TAU)
        };

        let base_mag = if raw_sweep <= 1e-9 || raw_sweep >= std::f64::consts::TAU - 1e-9 {
            if allow_full_circle && chord_xy <= FULL_CIRCLE_ENDPOINT_EPS_MM {
                std::f64::consts::TAU
            } else {
                // Non-360° arc whose angle collapsed near 0/2π: linearize safely rather than
                // promoting into a full 360° circle or dropping the endpoint move.
                self.linear_to(arc.end_wcs, arc.feed_mm_min, arc.role);
                return;
            }
        } else {
            raw_sweep
        };

        let is_full_or_multi_turn = base_mag >= std::f64::consts::TAU - 1e-6 || arc.turns > 0;

        if !is_full_or_multi_turn {
            let sagitta_mm = arc.radius_mm * (1.0 - (0.5 * base_mag).cos());
            if arc.radius_mm > MAX_CL_ARC_RADIUS_MM {
                if sagitta_mm <= 0.002 {
                    self.linear_to(arc.end_wcs, arc.feed_mm_min, arc.role);
                } else {
                    // Subdivide long huge-radius arc into chord-bounded linear segments (`<= 0.002 mm`).
                    let cos_arg = (1.0 - (0.002 / arc.radius_mm).clamp(0.0, 0.5)).clamp(-1.0, 1.0);
                    let step_rad = (2.0 * cos_arg.acos()).max(1e-4);
                    let n_chords = ((base_mag / step_rad).ceil() as usize).clamp(2, 2048);
                    let signed = if arc.ccw { base_mag } else { -base_mag };
                    for k in 1..=n_chords {
                        let u = (k as f64) / (n_chords as f64);
                        let pt = if k == n_chords {
                            arc.end_wcs
                        } else {
                            let theta = a0 + signed * u;
                            let r_u = r_start + (r_end - r_start) * u;
                            DVec3::new(
                                arc.center_xy.x + r_u * theta.cos(),
                                arc.center_xy.y + r_u * theta.sin(),
                                prev.z + (arc.end_wcs.z - prev.z) * u,
                            )
                        };
                        self.linear_to(pt, arc.feed_mm_min, arc.role);
                    }
                }
                return;
            }
            if chord_xy < MIN_CL_ARC_CHORD_MM
                || sagitta_mm < MIN_CL_ARC_SAGITTA_MM
                || base_mag <= 1e-5
            {
                self.linear_to(arc.end_wcs, arc.feed_mm_min, arc.role);
                return;
            }
        }

        // If a full 360° circle has `turns >= 1`, `turns` counts EXTRA 360° revolutions beyond the base sweep
        let total_mag = base_mag + f64::from(arc.turns) * std::f64::consts::TAU;
        if total_mag * arc.radius_mm <= 1e-6 && (arc.end_wcs.z - prev.z).abs() <= 1e-6 {
            return;
        }

        let signed_sweep_rad = if arc.ccw { total_mag } else { -total_mag };
        let dir = if arc.ccw { ArcDir::CCW } else { ArcDir::CW };
        let center_offset_ijk = DVec3::new(arc.center_xy.x - prev.x, arc.center_xy.y - prev.y, 0.0);

        self.segments_wcs.push(ToolpathSegment3D {
            start_wcs: prev,
            end_wcs: arc.end_wcs,
            motion: SegmentMotion3D::Arc {
                plane: ArcPlane::XY,
                dir,
                center_wcs: DVec3::new(arc.center_xy.x, arc.center_xy.y, prev.z),
                radius_mm: arc.radius_mm,
                signed_sweep_rad,
                feed_mm_min: arc.feed_mm_min,
                role: arc.role,
            },
            start_rotary_deg: self.current_rotary_deg,
            end_rotary_deg: self.current_rotary_deg,
        });
        self.current_wcs = Some(arc.end_wcs);
        self.events.push(ClEvent::ArcMove {
            plane: ArcPlane::XY,
            dir,
            end_wcs: arc.end_wcs,
            center_offset_ijk,
            radius_mm: arc.radius_mm,
            turns: arc.turns,
            feed_mm_min: arc.feed_mm_min,
            role: arc.role,
        });
    }

    /// Emits a vertical `XZ` (`G18`) or `YZ` (`G19`) circular arc (used for vertical lead-in/lead-out when aligned).
    pub fn arc_vertical_plane_to(&mut self, arc: VerticalArcMove) {
        let Some(prev) = self.current_wcs else {
            return;
        };
        if !is_finite_vec3(arc.end_wcs)
            || !is_finite_vec3(arc.center_wcs)
            || arc.radius_mm <= 1e-5
            || arc.signed_sweep_rad.abs() * arc.radius_mm <= 1e-6
            || arc.feed_mm_min <= 1e-6
        {
            return;
        }
        let dir = if arc.signed_sweep_rad >= 0.0 {
            ArcDir::CCW
        } else {
            ArcDir::CW
        };
        let center_offset_ijk = arc.center_wcs - prev;
        self.segments_wcs.push(ToolpathSegment3D {
            start_wcs: prev,
            end_wcs: arc.end_wcs,
            motion: SegmentMotion3D::Arc {
                plane: arc.plane,
                dir,
                center_wcs: arc.center_wcs,
                radius_mm: arc.radius_mm,
                signed_sweep_rad: arc.signed_sweep_rad,
                feed_mm_min: arc.feed_mm_min,
                role: arc.role,
            },
            start_rotary_deg: self.current_rotary_deg,
            end_rotary_deg: self.current_rotary_deg,
        });
        self.current_wcs = Some(arc.end_wcs);
        self.events.push(ClEvent::ArcMove {
            plane: arc.plane,
            dir,
            end_wcs: arc.end_wcs,
            center_offset_ijk,
            radius_mm: arc.radius_mm,
            turns: 0,
            feed_mm_min: arc.feed_mm_min,
            role: arc.role,
        });
    }

    /// Emits all segments of an [`ArcPolyline2D`] at constant `z_wcs` (or linearly interpolating from `z_start` to `z_end`
    /// proportional to arc-length for spiral/linear ramps!), preserving every analytic `ArcSegment2D::Arc` as `ClEvent::ArcMove`!
    pub fn emit_polyline_2d_z_interp(
        &mut self,
        poly: &ArcPolyline2D,
        z_start: f64,
        z_end: f64,
        feed_mm_min: f64,
        role: MotionRole,
    ) {
        let total_len = poly.perimeter();
        if total_len <= 1e-7 {
            return;
        }
        let mut accum = 0.0;
        for seg in &poly.segments {
            let len = seg.length();
            if len <= 1e-7 {
                continue;
            }
            let s0 = seg.start();
            let z0 = z_start + (z_end - z_start) * (accum / total_len);
            if self
                .current_wcs
                .is_none_or(|cur| cur.distance(DVec3::new(s0.x, s0.y, z0)) > 1e-7)
            {
                self.linear_to(DVec3::new(s0.x, s0.y, z0), feed_mm_min, role);
            }
            accum += len;
            let z1 = z_start + (z_end - z_start) * (accum / total_len).clamp(0.0, 1.0);
            match *seg {
                ArcSegment2D::Line { end, .. } => {
                    self.linear_to(DVec3::new(end.x, end.y, z1), feed_mm_min, role);
                }
                ArcSegment2D::Arc {
                    start,
                    end,
                    center,
                    radius,
                    ccw,
                } => {
                    let is_explicit_full_circle = start.distance(end) <= 1e-9 && radius > 1e-4;
                    self.arc_xy_to_checked(
                        XyArcMove {
                            end_wcs: DVec3::new(end.x, end.y, z1),
                            center_xy: center,
                            radius_mm: radius,
                            ccw,
                            turns: 0,
                            feed_mm_min,
                            role,
                        },
                        is_explicit_full_circle,
                    );
                }
            }
        }
    }

    /// Emits a typed [`ClEvent::DrillCycle`] AND records its expanded physical peck/retract motions in `segments_wcs`.
    pub fn emit_drill_cycle(&mut self, spec: DrillCycleSpec) {
        let hole_xy = DVec2::new(spec.bottom_wcs.x, spec.bottom_wcs.y);
        let start_rapid = DVec3::new(
            hole_xy.x,
            hole_xy.y,
            spec.clear_z_wcs.max(spec.r_plane_z_wcs),
        );
        if self.current_wcs.is_none_or(|c| {
            DVec2::new(c.x, c.y).distance(hole_xy) > 1e-5 || c.z < spec.r_plane_z_wcs - 1e-5
        }) {
            self.rapid_to(start_rapid);
        }

        // Expand physical motions into `segments_wcs` for viewport visualization, time estimation, and crash checks
        let mut expanded =
            expand_drill_cycle_segments(self.current_wcs.unwrap_or(start_rapid), spec);
        for seg in &mut expanded {
            seg.start_rotary_deg = self.current_rotary_deg;
            seg.end_rotary_deg = self.current_rotary_deg;
        }
        if let Some(last) = expanded.last() {
            self.current_wcs = Some(last.end_wcs);
        }
        self.segments_wcs.extend(expanded);
        if spec.dwell_sec.is_finite() && spec.dwell_sec > 0.0 {
            self.dwell_total_sec += spec.dwell_sec;
        }

        self.events.push(ClEvent::DrillCycle {
            kind: spec.kind,
            bottom_wcs: spec.bottom_wcs,
            r_plane_z_wcs: spec.r_plane_z_wcs,
            clear_z_wcs: spec.clear_z_wcs,
            peck_q_mm: spec.peck_q_mm,
            decreasing_factor: spec.decreasing_factor,
            min_peck_mm: spec.min_peck_mm,
            chip_break_retract_mm: spec.chip_break_retract_mm,
            dwell_sec: spec.dwell_sec,
            feed_mm_min: spec.feed_mm_min,
        });
    }

    /// Finalizes `GeneratedToolpath` and patches `OperationStart.est_time_sec` with computed cycle time.
    pub fn finish(mut self) -> GeneratedToolpath {
        let stats = compute_toolpath_stats(
            &self.events,
            &self.segments_wcs,
            self.pass_count,
            Some(self.dwell_total_sec),
            self.max_rotary_rate_deg_min,
        );
        for ev in &mut self.events {
            if let ClEvent::OperationStart { est_time_sec, .. } = ev {
                *est_time_sec = stats.total_est_time_sec;
            }
        }

        GeneratedToolpath {
            op_id: self.op_id,
            events: self.events,
            segments_wcs: self.segments_wcs,
            stats,
            tab_markers_wcs: self.tab_markers_wcs,
            warnings: self.warnings,
            clearing_stage: self.clearing_stage,
            rapid_lifts_inserted: 0,
            max_lifted_z_wcs: 0.0,
        }
    }
}

/// Expands a [`DrillCycleSpec`] into explicit `Rapid` and `Linear` plunge/retract spans.
pub fn expand_drill_cycle_segments(
    start_wcs: DVec3,
    spec: DrillCycleSpec,
) -> Vec<ToolpathSegment3D> {
    let DrillCycleSpec {
        kind,
        bottom_wcs,
        r_plane_z_wcs,
        clear_z_wcs,
        peck_q_mm,
        decreasing_factor,
        min_peck_mm,
        chip_break_retract_mm,
        dwell_sec: _,
        feed_mm_min,
    } = spec;
    let mut out = Vec::new();
    let x = bottom_wcs.x;
    let y = bottom_wcs.y;
    let clear_z = clear_z_wcs.max(r_plane_z_wcs);
    let r_pt = DVec3::new(x, y, r_plane_z_wcs);

    if start_wcs.distance(r_pt) > 1e-7 {
        out.push(ToolpathSegment3D {
            start_wcs,
            end_wcs: r_pt,
            motion: SegmentMotion3D::Rapid,
            start_rotary_deg: 0.0,
            end_rotary_deg: 0.0,
        });
    }

    // Track only the axial `cur_z` scalar across the peck loop while keeping `(x, y)` constant.
    //
    // WORKAROUND (LLVM 22 / 23 x86-64 SSE2 `opt-level = 3` miscompilation, reproduced on rustc
    // 1.95.0 / 1.99.1 / 1.100.0): mutating a full `DVec3` across the `DeepPeck` loop causes SLP
    // vectorization to create a `<2 x double>` PHI for `(x, y)` alongside an extracted scalar `x`.
    // The baseline x86-64 SSE2 backend then reloads the scalar `x` spill slot via `movsd` (which
    // zeroes bits 64..127) and writes it via `movapd` into the 128-bit vector PHI slot, silently
    // corrupting `start_wcs.y` to `0.0` on intermediate peck-retract rapids. Keeping `(x, y)`
    // immutable and tracking only `cur_z: f64` avoids the vector/scalar PHI pattern entirely.
    let mut cur_z = r_plane_z_wcs;
    let push_axial_rapid = |out: &mut Vec<ToolpathSegment3D>, cur_z: &mut f64, dst_z: f64| {
        if (*cur_z - dst_z).abs() > 1e-7 {
            out.push(ToolpathSegment3D {
                start_wcs: DVec3::new(x, y, *cur_z),
                end_wcs: DVec3::new(x, y, dst_z),
                motion: SegmentMotion3D::Rapid,
                start_rotary_deg: 0.0,
                end_rotary_deg: 0.0,
            });
            *cur_z = dst_z;
        }
    };
    let push_axial_plunge = |out: &mut Vec<ToolpathSegment3D>, cur_z: &mut f64, dst_z: f64| {
        if (*cur_z - dst_z).abs() > 1e-7 {
            out.push(ToolpathSegment3D {
                start_wcs: DVec3::new(x, y, *cur_z),
                end_wcs: DVec3::new(x, y, dst_z),
                motion: SegmentMotion3D::Linear {
                    feed_mm_min,
                    role: MotionRole::Plunge,
                },
                start_rotary_deg: 0.0,
                end_rotary_deg: 0.0,
            });
            *cur_z = dst_z;
        }
    };

    match kind {
        DrillCycleKind::Spot | DrillCycleKind::Simple => {
            push_axial_plunge(&mut out, &mut cur_z, bottom_wcs.z);
            push_axial_rapid(&mut out, &mut cur_z, clear_z);
        }
        DrillCycleKind::ChipBreak | DrillCycleKind::DeepPeck => {
            let mut current_peck = peck_q_mm.max(0.1);
            let min_peck = min_peck_mm.clamp(0.05, current_peck);
            let factor = decreasing_factor.unwrap_or(1.0).clamp(0.25, 1.0);
            let chip_ret = chip_break_retract_mm.max(0.1);
            let re_entry_clearance = 0.5_f64;

            let mut drilled_z = r_plane_z_wcs;
            let mut guard = 0usize;
            while drilled_z > bottom_wcs.z + 1e-6 && guard < 2_000 {
                guard += 1;
                let next_z = (drilled_z - current_peck).max(bottom_wcs.z);
                push_axial_plunge(&mut out, &mut cur_z, next_z);
                drilled_z = next_z;

                if drilled_z <= bottom_wcs.z + 1e-6 {
                    break;
                }

                match kind {
                    DrillCycleKind::ChipBreak => {
                        let lift_z = (drilled_z + chip_ret).min(r_plane_z_wcs);
                        push_axial_rapid(&mut out, &mut cur_z, lift_z);
                    }
                    DrillCycleKind::DeepPeck => {
                        push_axial_rapid(&mut out, &mut cur_z, r_plane_z_wcs);
                        let safe_resume_z = (drilled_z + re_entry_clearance).min(r_plane_z_wcs);
                        push_axial_rapid(&mut out, &mut cur_z, safe_resume_z);
                    }
                    _ => {}
                }
                current_peck = (current_peck * factor).max(min_peck);
            }
            push_axial_rapid(&mut out, &mut cur_z, clear_z);
        }
    }

    out
}

/// Rebuilds synchronized [`ToolpathSegment3D`] spans from a [`ClEvent`] stream
/// (keeping `SimulationTimeline` and `ToolpathStats` 100% consistent with `events`).
pub fn rebuild_segments_from_events(events: &[ClEvent]) -> Vec<ToolpathSegment3D> {
    let mut tb = ToolpathBuilder::new("__feed_opt_rebuild");
    for ev in events {
        match ev {
            ClEvent::RapidMove { end_wcs } => tb.rapid_to(*end_wcs),
            ClEvent::LinearMove {
                end_wcs,
                feed_mm_min,
                role,
            } => tb.linear_to(*end_wcs, *feed_mm_min, *role),
            ClEvent::ArcMove {
                plane,
                dir,
                end_wcs,
                center_offset_ijk,
                radius_mm,
                turns,
                feed_mm_min,
                role,
            } => {
                if let Some(prev) = tb.current_pos() {
                    match plane {
                        ArcPlane::XY => {
                            let center_xy = DVec2::new(
                                prev.x + center_offset_ijk.x,
                                prev.y + center_offset_ijk.y,
                            );
                            tb.arc_xy_to(XyArcMove {
                                end_wcs: *end_wcs,
                                center_xy,
                                radius_mm: *radius_mm,
                                ccw: matches!(dir, ArcDir::CCW),
                                turns: *turns,
                                feed_mm_min: *feed_mm_min,
                                role: *role,
                            });
                        }
                        ArcPlane::XZ | ArcPlane::YZ => {
                            let center_wcs = prev + *center_offset_ijk;
                            let (a0, a1) = match plane {
                                ArcPlane::XZ => (
                                    (prev.z - center_wcs.z).atan2(prev.x - center_wcs.x),
                                    (end_wcs.z - center_wcs.z).atan2(end_wcs.x - center_wcs.x),
                                ),
                                ArcPlane::YZ => (
                                    (prev.z - center_wcs.z).atan2(prev.y - center_wcs.y),
                                    (end_wcs.z - center_wcs.z).atan2(end_wcs.y - center_wcs.y),
                                ),
                                ArcPlane::XY => (0.0, 0.0),
                            };
                            let signed_sweep_rad = match dir {
                                ArcDir::CCW => (a1 - a0).rem_euclid(std::f64::consts::TAU),
                                ArcDir::CW => -(a0 - a1).rem_euclid(std::f64::consts::TAU),
                            };
                            tb.arc_vertical_plane_to(VerticalArcMove {
                                plane: *plane,
                                end_wcs: *end_wcs,
                                center_wcs,
                                radius_mm: *radius_mm,
                                signed_sweep_rad,
                                feed_mm_min: *feed_mm_min,
                                role: *role,
                            });
                        }
                    }
                }
            }
            ClEvent::RotaryIndex {
                angle_deg,
                rapid,
                feed_deg_min,
            } => tb.rotary_index_to(*angle_deg, *rapid, *feed_deg_min),
            ClEvent::RotaryRapidMove {
                end_wcs,
                rotary_deg,
            } => tb.rotary_rapid_to(*end_wcs, *rotary_deg),
            ClEvent::RotaryLinearMove {
                end_wcs,
                rotary_deg,
                feed_mm_min,
                effective_radius_mm,
                role,
            } => tb.rotary_linear_to(
                *end_wcs,
                *rotary_deg,
                *feed_mm_min,
                *effective_radius_mm,
                *role,
            ),
            ClEvent::DrillCycle {
                kind,
                bottom_wcs,
                r_plane_z_wcs,
                clear_z_wcs,
                peck_q_mm,
                decreasing_factor,
                min_peck_mm,
                chip_break_retract_mm,
                dwell_sec,
                feed_mm_min,
            } => {
                tb.emit_drill_cycle(DrillCycleSpec {
                    kind: *kind,
                    bottom_wcs: *bottom_wcs,
                    r_plane_z_wcs: *r_plane_z_wcs,
                    clear_z_wcs: *clear_z_wcs,
                    peck_q_mm: *peck_q_mm,
                    decreasing_factor: *decreasing_factor,
                    min_peck_mm: *min_peck_mm,
                    chip_break_retract_mm: *chip_break_retract_mm,
                    dwell_sec: *dwell_sec,
                    feed_mm_min: *feed_mm_min,
                });
            }
            _ => {}
        }
    }
    tb.segments_wcs
}

#[inline]
fn is_finite_vec3(v: DVec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn rotary_cutting_and_rapid_cycle_time_honors_surface_arc_and_angular_rate() {
        // 1. Surface-feed-limited rotary cutting move: R_eff = 20 mm, d_deg = 90°, feed = 600 mm/min (10 mm/s)
        //    s_arc = 20 * pi/2 = 31.4159265 mm -> dt_surface = 3.14159 s
        //    dt_rotary = 90 / (3600 / 60) = 1.50 s -> dt = max(3.14159, 1.50) = 3.14159 s
        let mut tb = ToolpathBuilder::new("rot_surf").with_max_rotary_rate_deg_min(3_600.0);
        tb.push_event(ClEvent::OperationStart {
            op_id: "rot_surf".to_string(),
            op_name: "Rotary Surface".to_string(),
            strategy_name: "Rotary2Linear".to_string(),
            est_time_sec: 0.0,
        });
        tb.rotary_rapid_to(DVec3::new(0.0, 0.0, 20.0), 0.0);
        tb.rotary_linear_to(
            DVec3::new(0.0, 0.0, 20.0),
            90.0,
            600.0,
            20.0,
            MotionRole::Cut,
        );
        let tp = tb.finish();

        let expected_arc = 20.0 * std::f64::consts::FRAC_PI_2;
        let expected_sec = (expected_arc / 600.0) * 60.0;
        assert!(
            (tp.stats.cutting_distance_mm - expected_arc).abs() < 1e-6,
            "expected cutting distance {expected_arc:.6} mm, got {:.6} mm",
            tp.stats.cutting_distance_mm
        );
        assert!(
            (tp.stats.est_cutting_time_sec - expected_sec).abs() < 1e-6,
            "expected surface-limited cutting time {expected_sec:.6} s, got {:.6} s",
            tp.stats.est_cutting_time_sec
        );
        let op_start_sec = tp
            .events
            .iter()
            .find_map(|e| match e {
                ClEvent::OperationStart { est_time_sec, .. } => Some(*est_time_sec),
                _ => None,
            })
            .unwrap();
        assert!((op_start_sec - tp.stats.total_est_time_sec).abs() < 1e-9);

        // 2. Angular-rate-limited rotary cutting move: R_eff = 5 mm, d_deg = 90°, feed = 1200 mm/min,
        //    max_rotary_rate = 1800 deg/min (30 deg/s) -> dt_rotary = 3.0 s > dt_surface (~0.393 s)
        let mut tb_slow = ToolpathBuilder::new("rot_slow").with_max_rotary_rate_deg_min(1_800.0);
        tb_slow.rotary_rapid_to(DVec3::new(0.0, 0.0, 5.0), 0.0);
        tb_slow.rotary_linear_to(
            DVec3::new(0.0, 0.0, 5.0),
            90.0,
            1_200.0,
            5.0,
            MotionRole::Cut,
        );
        let mut tp_slow = tb_slow.finish();
        assert!(
            (tp_slow.stats.est_cutting_time_sec - 3.0).abs() < 1e-6,
            "expected angular-rate-limited 3.0 s, got {:.6} s",
            tp_slow.stats.est_cutting_time_sec
        );

        // recompute_stats_with_rotary_rate reproduces builder finish() identically and updates with new rate
        let orig_stats = tp_slow.stats;
        tp_slow.recompute_stats_with_rotary_rate(1_800.0);
        assert_eq!(tp_slow.stats, orig_stats);
        tp_slow.recompute_stats_with_rotary_rate(900.0);
        assert!(
            (tp_slow.stats.est_cutting_time_sec - 6.0).abs() < 1e-6,
            "halving max_rotary_rate to 900 deg/min must double angular-limited time to 6.0 s, got {:.6} s",
            tp_slow.stats.est_cutting_time_sec
        );

        // 3. Rapid angular index: 180° at 3600 deg/min (60 deg/s) -> 3.0 s rapid time
        let mut tb_idx = ToolpathBuilder::new("rot_idx").with_max_rotary_rate_deg_min(3_600.0);
        tb_idx.rotary_rapid_to(DVec3::new(0.0, 0.0, 30.0), 0.0);
        tb_idx.rotary_index_to(180.0, true, None);
        let tp_idx = tb_idx.finish();
        assert!(
            (tp_idx.stats.est_rapid_time_sec - 3.0).abs() < 1e-6,
            "expected 180° rapid index at 3600 deg/min = 3.0 s, got {:.6} s",
            tp_idx.stats.est_rapid_time_sec
        );
    }

    #[test]
    fn non_rotary_3axis_toolpath_stats_are_unchanged() {
        let mut tb = ToolpathBuilder::new("linear_3axis").with_max_rotary_rate_deg_min(600.0);
        tb.rapid_to(DVec3::new(0.0, 0.0, 10.0));
        tb.linear_to(DVec3::new(100.0, 0.0, 10.0), 600.0, MotionRole::Cut);
        let tp = tb.finish();
        assert!((tp.stats.cutting_distance_mm - 100.0).abs() < 1e-9);
        assert!((tp.stats.est_cutting_time_sec - 10.0).abs() < 1e-9);
    }

    #[test]
    fn arc_xy_to_linearizes_micro_and_huge_radius_arcs_and_blocks_accidental_full_circle() {
        // 1. Open micro-arc near coincident endpoints must linearize, never promote to 360°.
        let mut tb = ToolpathBuilder::new("micro_arc");
        tb.rapid_to(DVec3::new(10.0, 0.0, -1.0));
        tb.arc_xy_to_open(XyArcMove {
            end_wcs: DVec3::new(10.0, 0.0002, -1.0),
            center_xy: DVec2::ZERO,
            radius_mm: 10.0,
            ccw: true,
            turns: 0,
            feed_mm_min: 600.0,
            role: MotionRole::Cut,
        });
        let tp = tb.finish();
        assert_eq!(tp.stats.arc_move_count, 0);
        assert!(tp.stats.cutting_distance_mm < 0.001);

        // 2. Huge-radius (> 5000 mm) arc must linearize instead of emitting an ArcMove.
        let mut tb_huge = ToolpathBuilder::new("huge_arc");
        let r = 20_000.0_f64;
        let theta = 5.0 / r;
        tb_huge.rapid_to(DVec3::new(r, 0.0, -1.0));
        tb_huge.arc_xy_to_open(XyArcMove {
            end_wcs: DVec3::new(r * theta.cos(), r * theta.sin(), -1.0),
            center_xy: DVec2::ZERO,
            radius_mm: r,
            ccw: true,
            turns: 0,
            feed_mm_min: 600.0,
            role: MotionRole::Cut,
        });
        let tp_huge = tb_huge.finish();
        assert_eq!(tp_huge.stats.arc_move_count, 0);
        assert!((tp_huge.stats.cutting_distance_mm - 5.0).abs() < 0.01);

        // 3. Explicit coincident-endpoint full circle in `arc_xy_to` still emits a 2π arc.
        let mut tb_full = ToolpathBuilder::new("full_arc");
        tb_full.rapid_to(DVec3::new(5.0, 0.0, -1.0));
        tb_full.arc_xy_to(XyArcMove {
            end_wcs: DVec3::new(5.0, 0.0, -2.0),
            center_xy: DVec2::ZERO,
            radius_mm: 5.0,
            ccw: true,
            turns: 0,
            feed_mm_min: 600.0,
            role: MotionRole::Ramp,
        });
        let tp_full = tb_full.finish();
        assert_eq!(tp_full.stats.arc_move_count, 1);
    }
}
