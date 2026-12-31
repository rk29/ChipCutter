use chip_cad::{
    BodyId, CadDocument, EntitySignatureKind, FaceId, GeometricSignature, SelectionBinding,
    SurfaceKind, align_edge_rotation_matrix, axis_angle_rotation_matrix,
    euler_xyz_deg_to_rotation_matrix, rotation_matrix_to_xyz_euler_deg,
    shortest_arc_rotation_to_neg_z,
};
use chip_math::{Aabb2, Aabb3, DMat3, DMat4, DVec2, DVec3, DisplayUnit, EvalContext, RigidFrame3};
use chip_sketch::{
    FaceSketchOriginMode, SketchAnchor, SketchFaceBinding, SketchLayer, SketchPlaneRef,
};
use serde::{Deserialize, Serialize};

use crate::{
    heights::SetupHeights,
    operation::Operation,
    rotary::{ResolvedRotaryConfig, RotaryConfig},
    stock::{
        ResolvedStockGeometry, StockConfig, StockTransform, compute_tight_oriented_model_aabb,
    },
    wcs::{
        AxisAnchor, BoxAnchor27, CamError, PinWcsZDatum, WcsConfig, WcsOriginMode, WorkOffsetSlot,
    },
    workholding::{FixtureBody, FixtureKind, GridCoord, grid_coord_to_xy_mm},
};

fn default_post_profile() -> String {
    "grbl".to_string()
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[inline]
fn clean_zero(v: f64) -> f64 {
    if v.abs() <= 1e-12 { 0.0 } else { v }
}

#[inline]
fn clean_pose_scalar(v: f64) -> f64 {
    if v.abs() <= 1e-9 { 0.0 } else { v }
}

#[inline]
fn clean_pose_vec3(v: DVec3) -> [f64; 3] {
    [
        clean_pose_scalar(v.x),
        clean_pose_scalar(v.y),
        clean_pose_scalar(v.z),
    ]
}

fn is_zero_vec3(v: &[f64; 3]) -> bool {
    v.iter().all(|x| x.abs() <= 1e-9)
}

/// Rigid per-Setup 3D model orientation & placement (`SE(3)`, no scale).
///
/// Maps canonical [`CadDocument`] coordinates (`p_cad`) into Setup-posed world coordinates
/// (`p_posed = Rz(rz) * Ry(ry) * Rx(rx) * p_cad + translate_mm`) without cloning or
/// re-tessellating the shared `CadDocument`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SetupModelTransform {
    #[serde(default, skip_serializing_if = "is_zero_vec3")]
    pub rotate_deg: [f64; 3],
    #[serde(default, skip_serializing_if = "is_zero_vec3")]
    pub translate_mm: [f64; 3],
}

impl Default for SetupModelTransform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl SetupModelTransform {
    /// Identity rigid pose (`rotate_deg = [0, 0, 0]`, `translate_mm = [0, 0, 0]`).
    pub const IDENTITY: Self = Self {
        rotate_deg: [0.0, 0.0, 0.0],
        translate_mm: [0.0, 0.0, 0.0],
    };

    /// Direct Euler `Rx/Ry/Rz` (degrees) + XYZ translation (`mm`) constructor.
    pub const fn with_euler_deg(rotate_deg: [f64; 3], translate_mm: [f64; 3]) -> Self {
        Self {
            rotate_deg,
            translate_mm,
        }
    }

    /// Standard `Y-Up -> Z-Up` preset (`+90°` around `+X`).
    pub const fn y_up_to_z_up() -> Self {
        Self {
            rotate_deg: [90.0, 0.0, 0.0],
            translate_mm: [0.0, 0.0, 0.0],
        }
    }

    /// Returns `true` when rotation and translation are zero within `1e-9`.
    #[inline]
    pub fn is_identity(&self) -> bool {
        is_zero_vec3(&self.rotate_deg) && is_zero_vec3(&self.translate_mm)
    }

    /// Validates that all rotation and translation components are finite.
    pub fn validate(&self) -> Result<(), CamError> {
        for (name, v) in [
            ("model_transform.rotate_deg[0]", self.rotate_deg[0]),
            ("model_transform.rotate_deg[1]", self.rotate_deg[1]),
            ("model_transform.rotate_deg[2]", self.rotate_deg[2]),
            ("model_transform.translate_mm[0]", self.translate_mm[0]),
            ("model_transform.translate_mm[1]", self.translate_mm[1]),
            ("model_transform.translate_mm[2]", self.translate_mm[2]),
        ] {
            if !v.is_finite() {
                return Err(CamError::InvalidParameter {
                    param: name,
                    value: v,
                    reason: "must be finite (not NaN or Inf)",
                });
            }
        }
        Ok(())
    }

    /// Exact `f64` rotation matrix `R = Rz(rz) * Ry(ry) * Rx(rx)`.
    #[inline]
    pub fn rotation_matrix(&self) -> DMat3 {
        if is_zero_vec3(&self.rotate_deg) {
            DMat3::IDENTITY
        } else {
            euler_xyz_deg_to_rotation_matrix(self.rotate_deg)
        }
    }

    /// Canonical `SE(3)` [`RigidFrame3`] mapping canonical `CadDocument` coordinates (`local`)
    /// into Setup-posed world coordinates (`world`: `p_posed = R * p_cad + t`).
    #[inline]
    pub fn to_rigid_frame(&self) -> RigidFrame3 {
        if self.is_identity() {
            RigidFrame3::IDENTITY
        } else {
            let r = self.rotation_matrix();
            RigidFrame3 {
                origin_mm: DVec3::from_array(self.translate_mm),
                x_axis: r.x_axis,
                y_axis: r.y_axis,
                z_axis: r.z_axis,
            }
        }
    }

    /// Homogeneous `4x4` matrix mapping canonical `CadDocument` points to Setup-posed world space.
    #[inline]
    pub fn to_dmat4(&self) -> DMat4 {
        self.to_rigid_frame().to_dmat4_local_to_world()
    }

    /// Exact rigid inverse `4x4` matrix mapping Setup-posed world points to canonical `CadDocument` space.
    #[inline]
    pub fn inverse_dmat4(&self) -> DMat4 {
        self.to_rigid_frame().to_dmat4_world_to_local()
    }

    /// Maps a canonical `CadDocument` point into Setup-posed world space.
    #[inline]
    pub fn transform_point(&self, p_cad: DVec3) -> DVec3 {
        self.rotation_matrix() * p_cad + DVec3::from_array(self.translate_mm)
    }

    /// Maps a canonical `CadDocument` direction vector into Setup-posed world space.
    #[inline]
    pub fn transform_dir(&self, d_cad: DVec3) -> DVec3 {
        self.rotation_matrix() * d_cad
    }

    /// Composes a posed-world-space rotation `delta_rot` about `pivot_world`:
    /// `R' = delta_rot * R`, `t' = delta_rot * (t - pivot_world) + pivot_world`.
    pub fn rotated_world(&self, delta_rot: DMat3, pivot_world: DVec3) -> Self {
        let new_r = delta_rot * self.rotation_matrix();
        let t = DVec3::from_array(self.translate_mm);
        let new_t = delta_rot * (t - pivot_world) + pivot_world;
        Self {
            rotate_deg: rotation_matrix_to_xyz_euler_deg(new_r),
            translate_mm: clean_pose_vec3(new_t),
        }
    }

    /// Rotates around an arbitrary finite non-zero 3D `axis` by `angle_deg` about `pivot_world`.
    pub fn rotated_axis_angle_deg(
        &self,
        axis: DVec3,
        angle_deg: f64,
        pivot_world: DVec3,
    ) -> Result<Self, CamError> {
        self.validate()?;
        if !angle_deg.is_finite() {
            return Err(CamError::InvalidParameter {
                param: "angle_deg",
                value: angle_deg,
                reason: "must be finite",
            });
        }
        if !pivot_world.is_finite() {
            return Err(CamError::InvalidParameter {
                param: "pivot_world",
                value: f64::NAN,
                reason: "must contain finite coordinates",
            });
        }
        if !axis.is_finite() || axis.length_squared() <= 1e-12 {
            return Err(CamError::InvalidParameter {
                param: "axis",
                value: axis.length(),
                reason: "must be finite and non-zero length",
            });
        }
        let delta = axis_angle_rotation_matrix(axis, angle_deg).map_err(|_| {
            CamError::InvalidParameter {
                param: "axis",
                value: axis.length(),
                reason: "must be finite and non-zero length",
            }
        })?;
        Ok(self.rotated_world(delta, pivot_world))
    }

    /// Rotates about `pivot_world` by the shortest arc mapping `face_normal_posed` to `-Z`
    /// so the picked planar face rests flat on the CNC table/spoilboard.
    pub fn laid_flat_normal_to_neg_z(&self, face_normal_posed: DVec3, pivot_world: DVec3) -> Self {
        if !pivot_world.is_finite() {
            return *self;
        }
        let Ok(delta) = shortest_arc_rotation_to_neg_z(face_normal_posed) else {
            return *self;
        };
        self.rotated_world(delta, pivot_world)
    }

    /// Rotates about `pivot_world` to align `edge_dir_posed` with `target_axis`.
    ///
    /// When `target_axis` lies in the XY plane (e.g. `+X` or `+Y`), rotates strictly around `+Z`
    /// so any previously flattened Z orientation is preserved. Rejects zero/non-finite inputs or
    /// vertical edges aligned to an XY target axis.
    pub fn aligned_edge_to_axis(
        &self,
        edge_dir_posed: DVec3,
        target_axis: DVec3,
        pivot_world: DVec3,
    ) -> Result<Self, CamError> {
        self.validate()?;
        if !pivot_world.is_finite() {
            return Err(CamError::InvalidParameter {
                param: "pivot_world",
                value: f64::NAN,
                reason: "must contain finite coordinates",
            });
        }
        if !edge_dir_posed.is_finite() || edge_dir_posed.length_squared() <= 1e-12 {
            return Err(CamError::InvalidParameter {
                param: "edge_dir",
                value: edge_dir_posed.length(),
                reason: "must be finite and non-zero length",
            });
        }
        if !target_axis.is_finite() || target_axis.length_squared() <= 1e-12 {
            return Err(CamError::InvalidParameter {
                param: "target_axis",
                value: target_axis.length(),
                reason: "must be finite and non-zero length",
            });
        }
        let delta = align_edge_rotation_matrix(edge_dir_posed, target_axis).map_err(|_| {
            CamError::InvalidParameter {
                param: "edge_dir",
                value: edge_dir_posed.z,
                reason: "edge direction has no XY projection to align around Z",
            }
        })?;
        Ok(self.rotated_world(delta, pivot_world))
    }

    /// Adds an incremental world-space translation `delta_mm`.
    pub fn translated_by(&self, delta_mm: DVec3) -> Self {
        if !delta_mm.is_finite() {
            return *self;
        }
        Self {
            rotate_deg: self.rotate_deg,
            translate_mm: [
                clean_pose_scalar(self.translate_mm[0] + delta_mm.x),
                clean_pose_scalar(self.translate_mm[1] + delta_mm.y),
                clean_pose_scalar(self.translate_mm[2] + delta_mm.z),
            ],
        }
    }

    /// Translates in XY so `posed_aabb`'s center lies at `(0, 0)`.
    pub fn centered_xy_for_aabb(&self, posed_aabb: Aabb3) -> Self {
        if !posed_aabb.is_valid() {
            return *self;
        }
        let c = posed_aabb.center();
        let mut out = *self;
        out.translate_mm[0] = clean_pose_scalar(out.translate_mm[0] - c.x);
        out.translate_mm[1] = clean_pose_scalar(out.translate_mm[1] - c.y);
        out
    }

    /// Translates in Z so `posed_aabb.min.z == 0.0` (rests on spoilboard `Z = 0`).
    pub fn dropped_bottom_to_z0_for_aabb(&self, posed_aabb: Aabb3) -> Self {
        if !posed_aabb.is_valid() {
            return *self;
        }
        let mut out = *self;
        out.translate_mm[2] = clean_pose_scalar(out.translate_mm[2] - posed_aabb.min.z);
        out
    }

    /// Translates in Z so `posed_aabb.max.z == 0.0` (top face sits at `Z = 0`).
    pub fn aligned_top_to_z0_for_aabb(&self, posed_aabb: Aabb3) -> Self {
        if !posed_aabb.is_valid() {
            return *self;
        }
        let mut out = *self;
        out.translate_mm[2] = clean_pose_scalar(out.translate_mm[2] - posed_aabb.max.z);
        out
    }

    /// Computes the tight axis-aligned bounding box of `doc` (filtered by `target_bodies`)
    /// in Setup-posed world coordinates without cloning `doc`, applying optional local-frame
    /// reflections `mirror_x` / `mirror_y` prior to the rigid transform.
    pub fn posed_aabb_for_doc_mirrored(
        &self,
        doc: &CadDocument,
        target_bodies: &[BodyId],
        mirror_x: bool,
        mirror_y: bool,
    ) -> Aabb3 {
        if !doc.has_3d_geometry() {
            return Aabb3::EMPTY;
        }
        if !mirror_x && !mirror_y {
            return self.posed_aabb_for_doc(doc, target_bodies);
        }
        let sx = if mirror_x { -1.0 } else { 1.0 };
        let sy = if mirror_y { -1.0 } else { 1.0 };
        let r = self.rotation_matrix();
        let t = DVec3::from_array(self.translate_mm);
        let rt_t = r.transpose() * t;
        let inv_frame = RigidFrame3 {
            origin_mm: DVec3::new(-rt_t.x * sx, -rt_t.y * sy, -rt_t.z),
            x_axis: DVec3::new(r.x_axis.x * sx, r.y_axis.x * sy, r.z_axis.x),
            y_axis: DVec3::new(r.x_axis.y * sx, r.y_axis.y * sy, r.z_axis.y),
            z_axis: DVec3::new(r.x_axis.z * sx, r.y_axis.z * sy, r.z_axis.z),
        };
        compute_tight_oriented_model_aabb(doc, target_bodies, &inv_frame).unwrap_or(Aabb3::EMPTY)
    }

    /// Computes the tight axis-aligned bounding box of `doc` (filtered by `target_bodies`)
    /// in Setup-posed world coordinates without cloning `doc`.
    pub fn posed_aabb_for_doc(&self, doc: &CadDocument, target_bodies: &[BodyId]) -> Aabb3 {
        if !doc.has_3d_geometry() {
            return Aabb3::EMPTY;
        }
        let pose = self.to_rigid_frame();
        // Frame `F_inv` such that `F_inv.world_to_local_point(p_cad) == pose.local_to_world_point(p_cad)`.
        let inv_frame = if pose == RigidFrame3::IDENTITY {
            RigidFrame3::IDENTITY
        } else {
            RigidFrame3 {
                origin_mm: pose.world_to_local_point(DVec3::ZERO),
                x_axis: pose.world_to_local_dir(DVec3::X),
                y_axis: pose.world_to_local_dir(DVec3::Y),
                z_axis: pose.world_to_local_dir(DVec3::Z),
            }
        };
        compute_tight_oriented_model_aabb(doc, target_bodies, &inv_frame).unwrap_or(Aabb3::EMPTY)
    }
}

/// Per-Setup independent rigid placement & inclusion control for a single project model (or a
/// specific STEP solid body via `body_index`).
///
/// When `Setup.part_placements` is empty, Setup resolution falls back bit-for-bit to legacy
/// `Setup.model_transform` + `Setup.target_bodies`. When non-empty, each entry controls whether
/// its part is `included` in this Setup and specifies its rigid `SetupModelTransform` directly
/// in Setup-posed space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupPartPlacement {
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_name_hint: Option<String>,
    /// Optional deterministic instance ID for patterned or mirrored copies (`#<instance_id>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    /// Optional parent pattern ID linking derived instances back to [`Setup::part_patterns`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_id: Option<String>,
    #[serde(default = "default_true")]
    pub included: bool,
    #[serde(default, skip_serializing_if = "SetupModelTransform::is_identity")]
    pub transform: SetupModelTransform,
    /// Reflect part-local X coordinates (`x -> -x`) prior to applying `transform`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_x: bool,
    /// Reflect part-local Y coordinates (`y -> -y`) prior to applying `transform`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_y: bool,
}

impl Default for SetupPartPlacement {
    fn default() -> Self {
        Self {
            model_id: String::new(),
            body_index: None,
            body_name_hint: None,
            instance_id: None,
            pattern_id: None,
            included: true,
            transform: SetupModelTransform::IDENTITY,
            mirror_x: false,
            mirror_y: false,
        }
    }
}

impl SetupPartPlacement {
    /// Returns the canonical [`chip_cad::PartKey`] identifying this model/body/instance placement.
    pub fn part_key(&self) -> chip_cad::PartKey {
        chip_cad::PartKey {
            model_id: self.model_id.clone(),
            body_index: self.body_index,
            instance_id: self.instance_id.clone(),
        }
    }

    /// Creates an included whole-model placement at identity pose.
    pub fn new(model_id: impl Into<String>) -> Self {
        Self {
            model_id: model_id.into(),
            ..Self::default()
        }
    }

    /// Creates an included per-body placement for a multi-body STEP model at identity pose.
    pub fn for_body(
        model_id: impl Into<String>,
        body_index: u32,
        body_name_hint: Option<String>,
    ) -> Self {
        Self {
            model_id: model_id.into(),
            body_index: Some(body_index),
            body_name_hint,
            ..Self::default()
        }
    }

    /// Returns `true` when this placement targets the same base `(model_id, body_index)` key
    /// with no `instance_id`.
    #[inline]
    pub fn matches_key(&self, model_id: &str, body_index: Option<u32>) -> bool {
        self.matches_full_key(model_id, body_index, None)
    }

    /// Returns `true` when this placement targets the exact `(model_id, body_index, instance_id)` key.
    #[inline]
    pub fn matches_full_key(
        &self,
        model_id: &str,
        body_index: Option<u32>,
        instance_id: Option<&str>,
    ) -> bool {
        self.model_id == model_id
            && self.body_index == body_index
            && self.instance_id.as_deref() == instance_id
    }

    /// Returns `true` when this placement matches the exact [`chip_cad::PartKey`].
    #[inline]
    pub fn matches_part_key(&self, key: &chip_cad::PartKey) -> bool {
        self.matches_full_key(&key.model_id, key.body_index, key.instance_id.as_deref())
    }

    /// Returns `true` when either reflection axis is enabled.
    #[inline]
    pub fn is_mirrored(&self) -> bool {
        self.mirror_x || self.mirror_y
    }

    /// Returns `true` when transform is identity and neither mirror flag is set.
    #[inline]
    pub fn is_identity_pose(&self) -> bool {
        self.transform.is_identity() && !self.mirror_x && !self.mirror_y
    }

    /// Computes this placement's posed AABB in Setup world coordinates, honoring `mirror_x` and `mirror_y`.
    pub fn posed_aabb_for_doc(&self, doc: &CadDocument, target_bodies: &[BodyId]) -> Aabb3 {
        self.transform
            .posed_aabb_for_doc_mirrored(doc, target_bodies, self.mirror_x, self.mirror_y)
    }

    /// Computes this placement's posed AABB in Setup world coordinates for `doc`, filtering to
    /// `BodyId(self.body_index)` when `self.body_index` is `Some` and honoring `mirror_x` /
    /// `mirror_y`.
    pub fn posed_aabb_for_own_body(&self, doc: &CadDocument) -> Aabb3 {
        match self.body_index {
            Some(bi) => self.posed_aabb_for_doc(doc, &[BodyId(bi)]),
            None => self.posed_aabb_for_doc(doc, &[]),
        }
    }

    /// Computes this placement's posed AABB in Setup world coordinates by looking up
    /// `self.model_id` in `part_cads`, filtering to `BodyId(self.body_index)` when present, and
    /// honoring `mirror_x` / `mirror_y`.
    ///
    /// Returns [`Aabb3::EMPTY`] when `self.model_id` is absent or has no 3D geometry.
    pub fn posed_aabb_in_map<D: std::borrow::Borrow<CadDocument>>(
        &self,
        part_cads: &std::collections::BTreeMap<String, D>,
    ) -> Aabb3 {
        let Some(doc) = part_cads
            .get(&self.model_id)
            .map(std::borrow::Borrow::borrow)
        else {
            return Aabb3::EMPTY;
        };
        self.posed_aabb_for_own_body(doc)
    }

    /// Validates that the placement's rigid transform components are finite.
    pub fn validate(&self) -> Result<(), CamError> {
        self.transform.validate()
    }
}

/// Single physical CNC clamping setup (`03-setups-wcs.md`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub target_bodies: Vec<BodyId>,
    #[serde(default, skip_serializing_if = "SetupModelTransform::is_identity")]
    pub model_transform: SetupModelTransform,
    /// Optional per-part independent placement & inclusion table for multi-model / multi-body
    /// Setups (empty = bit-identical fallback to `model_transform` + `target_bodies`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub part_placements: Vec<SetupPartPlacement>,
    /// Optional parametric part pattern specifications (rectangular, polar, mirror) whose derived
    /// instances are materialized in `part_placements` tagged with `pattern_id`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub part_patterns: Vec<crate::nesting::PartPatternSpec>,
    /// Optional 2D sheet nesting specification stored with this Setup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet_nest: Option<crate::nesting::SheetNestSpec>,
    #[serde(default)]
    pub wcs_slot: WorkOffsetSlot,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub post_profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_profile_file: Option<String>,
    #[serde(default)]
    pub wcs: WcsConfig,
    #[serde(default)]
    pub stock: StockConfig,
    #[serde(default, skip_serializing_if = "StockTransform::is_identity")]
    pub stock_transform: StockTransform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carryover_from_setup_id: Option<String>,
    #[serde(default, skip_serializing_if = "RotaryConfig::is_disabled")]
    pub rotary: RotaryConfig,
    #[serde(default)]
    pub heights: SetupHeights,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixtures: Vec<FixtureBody>,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub auto_avoid_fixtures_on_rapids: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub emit_probe_datum_macro: bool,
    #[serde(default)]
    pub operations: Vec<Operation>,
}

impl Setup {
    pub fn new(id: impl Into<String>, name: impl Into<String>, wcs_slot: WorkOffsetSlot) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            target_bodies: Vec::new(),
            model_transform: SetupModelTransform::IDENTITY,
            part_placements: Vec::new(),
            part_patterns: Vec::new(),
            sheet_nest: None,
            wcs_slot,
            post_profile: default_post_profile(),
            post_profile_file: None,
            wcs: WcsConfig::default(),
            stock: StockConfig::default(),
            stock_transform: StockTransform::IDENTITY,
            carryover_from_setup_id: None,
            rotary: RotaryConfig::default(),
            heights: SetupHeights::default(),
            fixtures: Vec::new(),
            auto_avoid_fixtures_on_rapids: true,
            emit_probe_datum_macro: false,
            operations: Vec::new(),
        }
    }

    /// Returns this setup's typed [`chip_tools::PostProfileRef`], rejecting ambiguous dual
    /// `post_profile` + `post_profile_file` configurations.
    ///
    /// Returns `Ok(None)` when neither `post_profile` nor `post_profile_file` is explicitly set
    /// (allowing the project's linked machine default post to take effect, or falling back to
    /// `"grbl"` for legacy projects).
    pub fn explicit_post_profile_ref(
        &self,
    ) -> Result<Option<chip_tools::PostProfileRef>, chip_tools::ProfileRefError> {
        let preset_opt = (!self.post_profile.is_empty()).then_some(self.post_profile.as_str());
        chip_tools::PostProfileRef::from_raw_fields(
            &format!("setup '{}'", self.id),
            preset_opt,
            self.post_profile_file.as_deref(),
            false,
        )
    }

    /// Returns this setup's effective typed [`chip_tools::PostProfileRef`], defaulting to
    /// `PostProfileRef::PresetId("grbl")` when neither `post_profile` nor `post_profile_file` is
    /// specified.
    pub fn post_profile_ref(
        &self,
    ) -> Result<chip_tools::PostProfileRef, chip_tools::ProfileRefError> {
        Ok(self
            .explicit_post_profile_ref()?
            .unwrap_or_else(|| chip_tools::PostProfileRef::PresetId(default_post_profile())))
    }

    /// Sets this setup's post-processor reference, clearing the opposite field immediately so
    /// serialization remains unambiguous.
    pub fn set_post_profile_ref(
        &mut self,
        post_ref: chip_tools::PostProfileRef,
    ) -> Result<(), chip_tools::ProfileRefError> {
        post_ref.validate()?;
        match post_ref {
            chip_tools::PostProfileRef::PresetId(id) => {
                self.post_profile = id;
                self.post_profile_file = None;
            }
            chip_tools::PostProfileRef::File(path) => {
                self.post_profile.clear();
                self.post_profile_file = Some(path);
            }
        }
        Ok(())
    }

    /// Syncs `self.rotary` parameters (`axis`, `chuck_end_positive`, `center_offset_wcs`,
    /// `chuck_diameter`, `chuck_length`) from `self.fixtures[fixture_idx]` when it is a
    /// [`FixtureKind::RotaryModule`]. Returns `true` if any field changed.
    pub fn sync_rotary_from_fixture(&mut self, fixture_idx: usize) -> bool {
        let Some(FixtureKind::RotaryModule(spec)) = self.fixtures.get(fixture_idx).map(|f| &f.kind)
        else {
            return false;
        };
        let mut changed = false;
        if self.rotary.axis != spec.axis {
            self.rotary.axis = spec.axis;
            changed = true;
        }
        if self.rotary.chuck_end_positive != spec.chuck_end_positive {
            self.rotary.chuck_end_positive = spec.chuck_end_positive;
            changed = true;
        }
        if self.rotary.center_offset_wcs != spec.center_offset_wcs {
            self.rotary.center_offset_wcs = spec.center_offset_wcs.clone();
            changed = true;
        }
        if self.rotary.chuck_diameter != spec.chuck_diameter {
            self.rotary.chuck_diameter = spec.chuck_diameter.clone();
            changed = true;
        }
        if self.rotary.chuck_length != spec.chuck_length {
            self.rotary.chuck_length = spec.chuck_length.clone();
            changed = true;
        }
        changed
    }

    /// Syncs every [`FixtureKind::RotaryModule`] fixture in `self.fixtures` from `self.rotary`
    /// (`axis`, `chuck_end_positive`, `center_offset_wcs`, `chuck_diameter`, `chuck_length`).
    /// Returns `true` if any fixture field changed.
    pub fn sync_rotary_fixtures_from_rotary(&mut self) -> bool {
        let mut changed = false;
        for fix in &mut self.fixtures {
            if let FixtureKind::RotaryModule(spec) = &mut fix.kind {
                if spec.axis != self.rotary.axis {
                    spec.axis = self.rotary.axis;
                    changed = true;
                }
                if spec.chuck_end_positive != self.rotary.chuck_end_positive {
                    spec.chuck_end_positive = self.rotary.chuck_end_positive;
                    changed = true;
                }
                if spec.center_offset_wcs != self.rotary.center_offset_wcs {
                    spec.center_offset_wcs = self.rotary.center_offset_wcs.clone();
                    changed = true;
                }
                if spec.chuck_diameter != self.rotary.chuck_diameter {
                    spec.chuck_diameter = self.rotary.chuck_diameter.clone();
                    changed = true;
                }
                if spec.chuck_length != self.rotary.chuck_length {
                    spec.chuck_length = self.rotary.chuck_length.clone();
                    changed = true;
                }
            }
        }
        changed
    }

    /// Returns `true` when this Setup requires true 3D volumetric (`Tri-Dexel`) stock simulation
    /// because it tilts stock out of the Setup XY plane (`stock_transform.has_xy_tilt()`), carries
    /// over multi-setup stock, executes an undercut strategy (`SlotUndercut`, `Dovetail`,
    /// `Undercut3D`), or assigns a relieved-neck undercut/thread cutter (`LollipopEndmill`,
    /// `SlotMill`, `DovetailCutter`, `ThreadMill`).
    pub fn requires_volumetric_sim(&self, tools: &[chip_tools::Tool]) -> bool {
        self.stock_transform.has_xy_tilt()
            || self.carryover_from_setup_id.is_some()
            || self.operations.iter().any(|op| {
                if op.suppressed {
                    return false;
                }
                if matches!(
                    op.kind,
                    crate::operation::OperationKind::SlotUndercut
                        | crate::operation::OperationKind::Dovetail
                        | crate::operation::OperationKind::Undercut3D
                ) {
                    return true;
                }
                op.tool_id
                    .as_ref()
                    .and_then(|tid| tools.iter().find(|t| &t.id == tid))
                    .is_some_and(|t| {
                        matches!(
                            t.geometry,
                            chip_tools::CutterGeometry::LollipopEndmill { .. }
                                | chip_tools::CutterGeometry::SlotMill { .. }
                                | chip_tools::CutterGeometry::DovetailCutter { .. }
                                | chip_tools::CutterGeometry::ThreadMill { .. }
                        )
                    })
            })
    }

    /// Resolves this Setup's orthonormal WCS [`RigidFrame3`], tight oriented model AABB,
    /// concrete [`ResolvedStockGeometry`], and Setup Z planes against `doc`.
    pub fn resolve(
        &mut self,
        doc: &CadDocument,
        display_unit: DisplayUnit,
    ) -> Result<ResolvedSetup, CamError> {
        self.resolve_immutable(doc, display_unit)
    }

    pub fn resolve_immutable(
        &self,
        doc: &CadDocument,
        display_unit: DisplayUnit,
    ) -> Result<ResolvedSetup, CamError> {
        self.resolve_with_sketches(doc, &[], display_unit)
    }

    /// Returns the effective `target_bodies` filter for `doc`: `self.target_bodies` when using
    /// legacy single-pose mode (`part_placements.is_empty()`), or an empty slice (all composed
    /// bodies) when `part_placements` is non-empty (excluded parts are already omitted during
    /// Setup document composition).
    #[inline]
    pub fn effective_target_bodies(&self) -> &[BodyId] {
        if self.part_placements.is_empty() {
            &self.target_bodies
        } else {
            &[]
        }
    }

    /// Resolves this Setup against either a 3D [`CadDocument`] OR, when `doc.bodies.is_empty()`,
    /// a Pure-2D virtual sheet bounded by `sketches` and `self.stock`'s sheet Z thickness.
    pub fn resolve_with_sketches(
        &self,
        doc: &CadDocument,
        sketches: &[SketchLayer],
        display_unit: DisplayUnit,
    ) -> Result<ResolvedSetup, CamError> {
        self.model_transform.validate()?;
        for placement in &self.part_placements {
            placement.validate()?;
        }
        self.stock_transform.validate()?;
        // When `part_placements` is non-empty, `doc` is already composed in Setup-posed space
        // with each included part transformed by its own `SetupPartPlacement.transform`.
        // When `part_placements` is empty, preserve the zero-copy uniform `model_transform` fast path.
        let model_pose = if doc.has_3d_geometry()
            && self.part_placements.is_empty()
            && !self.model_transform.is_identity()
        {
            self.model_transform.to_rigid_frame()
        } else {
            RigidFrame3::IDENTITY
        };
        let effective_bodies = self.effective_target_bodies();

        // 1. Orthonormal WCS rotation basis in posed setup world space (`origin == ZERO`)
        let rot_frame_posed = match self
            .wcs
            .orientation
            .resolve_rotation_with_pose(doc, &model_pose)
        {
            Ok(f) => f,
            Err(_) if !doc.has_3d_geometry() => return Err(CamError::Pure2dRequiresBoxWcs),
            Err(e) => return Err(e),
        };

        // Compose `rot_frame_cad` (`W_rot -> canonical CadDocument`) so zero-copy CAD queries
        // (`compute_tight_oriented_model_aabb`, `SelectedCadFeature`, and final `ResolvedSetup.frame`)
        // map directly between unmodified `CadDocument` coordinates and rotated Setup WCS!
        let rot_frame = if model_pose == RigidFrame3::IDENTITY {
            rot_frame_posed
        } else {
            RigidFrame3 {
                origin_mm: model_pose.world_to_local_point(rot_frame_posed.origin_mm),
                x_axis: model_pose.world_to_local_dir(rot_frame_posed.x_axis),
                y_axis: model_pose.world_to_local_dir(rot_frame_posed.y_axis),
                z_axis: model_pose.world_to_local_dir(rot_frame_posed.z_axis),
            }
        };

        // 2–3. Resolve model bounds & oriented stock bounds in rotated axes.
        // In Pure-2D mode (`!doc.has_3d_geometry()`) with `StockConfig::FixedBox`, anchor the fixed
        // stock directly to the Setup WCS origin rather than the sketch entities' AABB so:
        //   1. Moving a hole or sketch entity never drags the stock, WCS, or fixtures around, and
        //   2. 2D sketch `(X, Y)` maps 1:1 to Setup WCS `(X, Y)` (matching Hybrid 3D mode).
        let is_pure_2d_fixed_box =
            !doc.has_3d_geometry() && matches!(self.stock, StockConfig::FixedBox { .. });
        let (model_rot_aabb, stock_rot) = if is_pure_2d_fixed_box {
            let mut stock_clone = self.stock.clone();
            let base_ctx = EvalContext::new(display_unit);
            stock_clone.reevaluate(&base_ctx);
            let (wx, dy, hz) = match &stock_clone {
                StockConfig::FixedBox {
                    width_x,
                    depth_y,
                    height_z,
                    ..
                } => (width_x.value_mm, depth_y.value_mm, height_z.value_mm),
                _ => (0.0, 0.0, 0.0),
            };
            for (name, v) in [("width_x", wx), ("depth_y", dy), ("height_z", hz)] {
                if !v.is_finite() || v <= 0.0 {
                    return Err(CamError::InvalidStockDimension {
                        field: name,
                        value_mm: v,
                    });
                }
            }
            let raw_aabb = Aabb3::new(DVec3::new(0.0, 0.0, -hz), DVec3::new(wx, dy, 0.0));
            let anchor_raw = match &self.wcs.origin {
                WcsOriginMode::StockBoxPoint { anchor }
                | WcsOriginMode::ModelBoxPoint { anchor } => anchor.eval_on_aabb(&raw_aabb),
                WcsOriginMode::FixtureDatumPin { .. } => {
                    BoxAnchor27::TOP_CENTER.eval_on_aabb(&raw_aabb)
                }
                WcsOriginMode::SelectedCadFeature { .. } => {
                    return Err(CamError::Pure2dRequiresBoxWcs);
                }
            };
            let stock_aabb_rot = Aabb3::new(raw_aabb.min - anchor_raw, raw_aabb.max - anchor_raw);
            (
                stock_aabb_rot,
                ResolvedStockGeometry::axis_aligned_box(stock_aabb_rot)
                    .apply_stock_transform(self.stock_transform),
            )
        } else {
            let model_rot_aabb = if doc.has_3d_geometry() {
                compute_tight_oriented_model_aabb(doc, effective_bodies, &rot_frame)?
            } else {
                compute_pure_2d_sheet_rot_aabb(
                    &self.id,
                    sketches,
                    self.stock.pure_2d_sheet_thickness_mm(display_unit),
                    &rot_frame,
                )
            };

            let mut stock_clone = self.stock.clone();
            let stock_rot = if self.stock_transform.has_rotation() && doc.has_3d_geometry() {
                // Evaluate stock bounds in the stock's own rotated local frame so rotated
                // FixedBox blanks check fit against the part along the blank's actual axes and
                // RelativeBox margins expand strictly along the blank's faces without shifting
                // opposite faces.
                let r_stock = self.stock_transform.rotation_matrix();
                let stock_rot_frame = RigidFrame3 {
                    origin_mm: rot_frame.origin_mm,
                    x_axis: rot_frame.local_to_world_dir(r_stock.x_axis),
                    y_axis: rot_frame.local_to_world_dir(r_stock.y_axis),
                    z_axis: rot_frame.local_to_world_dir(r_stock.z_axis),
                };
                let model_in_stock_aabb =
                    compute_tight_oriented_model_aabb(doc, effective_bodies, &stock_rot_frame)?;
                let base_ctx = EvalContext::new(display_unit)
                    .with_var("model_top_z", model_in_stock_aabb.max.z)
                    .with_var("model_bottom_z", model_in_stock_aabb.min.z);
                stock_clone.reevaluate(&base_ctx);
                let local_stock = stock_clone.compute_oriented_bounds(&model_in_stock_aabb)?;
                let t = DVec3::from_array(self.stock_transform.translate_mm);
                match local_stock {
                    ResolvedStockGeometry::Box {
                        local_half_extents_mm,
                        frame_wcs: local_frame,
                        ..
                    } => {
                        let new_frame = RigidFrame3 {
                            origin_mm: r_stock * local_frame.origin_mm + t,
                            x_axis: (r_stock * local_frame.x_axis).normalize(),
                            y_axis: (r_stock * local_frame.y_axis).normalize(),
                            z_axis: (r_stock * local_frame.z_axis).normalize(),
                        };
                        ResolvedStockGeometry::oriented_box(new_frame, local_half_extents_mm)
                    }
                    ResolvedStockGeometry::Cylinder {
                        axis,
                        center_wcs: local_center,
                        axis_dir_wcs: local_axis_dir,
                        radius_mm,
                        min_axial_mm,
                        max_axial_mm,
                        ..
                    } => {
                        let half_len = 0.5 * (max_axial_mm - min_axial_mm).abs();
                        let new_center = r_stock * local_center + t;
                        let new_axis_dir = (r_stock * local_axis_dir).normalize_or_zero();
                        ResolvedStockGeometry::oriented_cylinder(
                            axis,
                            new_center,
                            new_axis_dir,
                            radius_mm,
                            half_len,
                        )
                    }
                }
            } else {
                // Exact unrotated fast path (bit-for-bit identical for all unrotated setups).
                let base_ctx = EvalContext::new(display_unit)
                    .with_var("model_top_z", model_rot_aabb.max.z)
                    .with_var("model_bottom_z", model_rot_aabb.min.z);
                stock_clone.reevaluate(&base_ctx);
                stock_clone
                    .compute_oriented_bounds(&model_rot_aabb)?
                    .apply_stock_transform(self.stock_transform)
            };
            (model_rot_aabb, stock_rot)
        };
        let stock_rot_aabb = stock_rot.aabb_wcs();

        // 4. Compute anchor point in rotated coordinates (before additional offset)
        let base_anchor_rot = match &self.wcs.origin {
            WcsOriginMode::StockBoxPoint { anchor } => anchor.eval_on_stock(&stock_rot),
            WcsOriginMode::ModelBoxPoint { anchor } => anchor.eval_on_aabb(&model_rot_aabb),
            WcsOriginMode::SelectedCadFeature { feature } => {
                if doc.bodies.is_empty() {
                    return Err(CamError::Pure2dRequiresBoxWcs);
                }
                let pt_world = feature.resolve_world_point(doc, rot_frame.z_axis)?;
                rot_frame.world_to_local_point(pt_world)
            }
            WcsOriginMode::FixtureDatumPin {
                fixture_id,
                pin_id,
                z_datum,
            } => resolve_fixture_datum_pin_in_rot_frame(
                &self.fixtures,
                fixture_id,
                pin_id,
                *z_datum,
                &model_rot_aabb,
                &stock_rot_aabb,
                display_unit,
            )?,
        };

        let mut wcs_clone = self.wcs.clone();
        let stock_sz = stock_rot_aabb.size();
        let wcs_ctx = EvalContext::new(display_unit)
            .with_var("stock_x", stock_sz.x)
            .with_var("stock_y", stock_sz.y)
            .with_var("stock_z", stock_sz.z);
        wcs_clone.reevaluate_offsets(&wcs_ctx);

        let extra_rot = DVec3::new(
            wcs_clone.additional_offset_wcs[0].value_mm,
            wcs_clone.additional_offset_wcs[1].value_mm,
            wcs_clone.additional_offset_wcs[2].value_mm,
        );

        let origin_rot = base_anchor_rot + extra_rot;
        let origin_world = rot_frame.local_to_world_point(origin_rot);
        let frame = rot_frame.with_origin(origin_world);

        // Shift rotated model & stock bounds by `-origin_rot` so `(0, 0, 0)` is the WCS origin!
        let shift_wcs = -origin_rot;
        let model_aabb_wcs = Aabb3::new(
            model_rot_aabb.min + shift_wcs,
            model_rot_aabb.max + shift_wcs,
        );
        let stock = stock_rot.shifted_by(shift_wcs);
        let stock_aabb_wcs = stock.aabb_wcs();

        // 5. Resolve Setup Clearance & Retract heights, optional 4th-axis rotary kinematics,
        //    and coherent fixture-plate datum shift & offset summary.
        let mut heights_clone = self.heights.clone();
        let setup_eval = build_setup_eval_context(display_unit, &model_aabb_wcs, &stock_aabb_wcs);
        heights_clone.reevaluate(&setup_eval);
        let (clearance_z_wcs, retract_z_wcs) =
            heights_clone.resolve(&model_aabb_wcs, &stock_aabb_wcs)?;
        let rotary = self
            .rotary
            .resolve_with_fixtures(&stock, &setup_eval, &self.fixtures);

        let fixture_plate_wcs_shift_xy_mm =
            if matches!(self.wcs.origin, WcsOriginMode::FixtureDatumPin { .. }) {
                let c = stock_aabb_wcs.center();
                DVec2::new(clean_zero(c.x), clean_zero(c.y))
            } else {
                DVec2::ZERO
            };
        let probed_pin_datum = compute_probed_pin_datum_summary(
            self,
            &model_aabb_wcs,
            &stock_aabb_wcs,
            &setup_eval,
            fixture_plate_wcs_shift_xy_mm,
        );

        Ok(ResolvedSetup {
            frame,
            model_pose,
            model_aabb_wcs,
            stock,
            rotary,
            clearance_z_wcs,
            retract_z_wcs,
            fixture_plate_wcs_shift_xy_mm,
            probed_pin_datum,
        })
    }
}

/// Secondary locating dowel pin on the same modular fixture plate, expressed relative to the
/// primary reference datum pin for tramming and setup verification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbedSecondaryPinSummary {
    pub pin_id: String,
    pub pin_name: String,
    pub grid_coord: GridCoord,
    pub pin_diameter_mm: f64,
    pub pin_xy_wcs_mm: [f64; 2],
    /// Vector from the primary reference pin to this secondary pin in WCS XY (`mm`).
    pub delta_from_primary_xy_mm: [f64; 2],
    /// Center-to-center Euclidean distance from the primary reference pin (`mm`).
    pub distance_from_primary_mm: f64,
    /// Angle from the primary reference pin (`deg` in `(-180, 180]`, `0°` = `+X`, `90°` = `+Y`).
    pub angle_from_primary_deg: f64,
}

/// Resolved probed dowel-pin datum and machinist XY setup-sheet offsets for a [`ResolvedSetup`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbedPinDatumSummary {
    pub fixture_id: String,
    pub fixture_name: String,
    pub pin_id: String,
    pub pin_name: String,
    pub grid_coord: GridCoord,
    pub grid_pitch_mm: f64,
    pub pin_diameter_mm: f64,
    pub z_datum: PinWcsZDatum,
    pub wcs_anchored_to_pin: bool,
    pub pin_xy_wcs_mm: [f64; 2],
    pub wcs_origin_from_pin_xy_mm: [f64; 2],
    pub part_center_from_pin_xy_mm: [f64; 2],
    pub stock_center_from_pin_xy_mm: [f64; 2],
    pub secondary_pins: Vec<ProbedSecondaryPinSummary>,
}

/// Concrete evaluated Setup WCS frame, bounds, stock geometry, optional rotary axis, and Z planes.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSetup {
    /// Composed orthonormal frame mapping Setup WCS (`local`) <-> canonical `CadDocument` (`world`).
    pub frame: RigidFrame3,
    /// Per-Setup rigid model pose mapping canonical `CadDocument` (`local`) -> Setup-posed world
    /// space (`world`). [`RigidFrame3::IDENTITY`] when `Setup.model_transform` is identity.
    pub model_pose: RigidFrame3,
    pub model_aabb_wcs: Aabb3,
    pub stock: ResolvedStockGeometry,
    pub rotary: Option<ResolvedRotaryConfig>,
    pub clearance_z_wcs: f64,
    pub retract_z_wcs: f64,
    /// XY shift applied to `FixturePlate` origins in WCS (`stock_aabb_wcs.center().xy` when
    /// `WcsOriginMode::FixtureDatumPin` is active, else `DVec2::ZERO`).
    pub fixture_plate_wcs_shift_xy_mm: DVec2,
    /// Resolved probed dowel-pin datum and machinist offset summary, populated whenever
    /// `WcsOriginMode::FixtureDatumPin` is active or an enabled `FixturePlate` marks a pin with
    /// `is_reference_datum == true`.
    pub probed_pin_datum: Option<ProbedPinDatumSummary>,
}

impl ResolvedSetup {
    /// Returns the Setup WCS frame expressed in Setup-posed world space (`model_pose * frame`),
    /// matching the 3D viewport's posed CAD solid. Identical to `self.frame` when `model_pose`
    /// is [`RigidFrame3::IDENTITY`].
    #[inline]
    pub fn wcs_frame_posed(&self) -> RigidFrame3 {
        if self.model_pose == RigidFrame3::IDENTITY {
            self.frame
        } else {
            RigidFrame3 {
                origin_mm: self.model_pose.local_to_world_point(self.frame.origin_mm),
                x_axis: self.model_pose.local_to_world_dir(self.frame.x_axis),
                y_axis: self.model_pose.local_to_world_dir(self.frame.y_axis),
                z_axis: self.model_pose.local_to_world_dir(self.frame.z_axis),
            }
        }
    }

    /// Builds an [`EvalContext`] populated with Setup-scoped variables (`stock_x`, `stock_y`,
    /// `stock_z`, `model_top_z`, `model_bottom_z`, plus `rotary_radius` when rotary is active).
    pub fn eval_context(&self, display_unit: DisplayUnit) -> EvalContext {
        let mut ctx =
            build_setup_eval_context(display_unit, &self.model_aabb_wcs, &self.stock.aabb_wcs());
        if let Some(rot) = self.rotary {
            ctx.set_var("rotary_radius", rot.stock_outer_radius_mm);
            ctx.set_var("rotary_clearance_r", rot.clearance_radius_mm);
        }
        ctx
    }
}

fn build_setup_eval_context(
    display_unit: DisplayUnit,
    model_aabb_wcs: &Aabb3,
    stock_aabb_wcs: &Aabb3,
) -> EvalContext {
    let sz = stock_aabb_wcs.size();
    EvalContext::new(display_unit)
        .with_var("stock_x", sz.x)
        .with_var("stock_y", sz.y)
        .with_var("stock_z", sz.z)
        .with_var("model_top_z", model_aabb_wcs.max.z)
        .with_var("model_bottom_z", model_aabb_wcs.min.z)
}

fn resolve_fixture_datum_pin_in_rot_frame(
    fixtures: &[FixtureBody],
    fixture_id: &str,
    pin_id: &str,
    z_datum: PinWcsZDatum,
    model_rot_aabb: &Aabb3,
    stock_rot_aabb: &Aabb3,
    display_unit: DisplayUnit,
) -> Result<DVec3, CamError> {
    let Some(fixture) = fixtures.iter().find(|f| f.id == fixture_id) else {
        return Err(CamError::InvalidFixtureDatumPin {
            fixture_id: fixture_id.to_string(),
            pin_id: pin_id.to_string(),
            reason: "referenced fixture_id does not exist on Setup".to_string(),
        });
    };
    if !fixture.enabled {
        return Err(CamError::InvalidFixtureDatumPin {
            fixture_id: fixture_id.to_string(),
            pin_id: pin_id.to_string(),
            reason: format!("referenced fixture '{}' is disabled", fixture.name),
        });
    }

    let mut eval_fix = fixture.clone();
    let eval_ctx = build_setup_eval_context(display_unit, model_rot_aabb, stock_rot_aabb);
    eval_fix.reevaluate(&eval_ctx);

    let FixtureKind::FixturePlate {
        z_top_ref,
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        z_offset,
        pins,
        ..
    } = &eval_fix.kind
    else {
        return Err(CamError::InvalidFixtureDatumPin {
            fixture_id: fixture_id.to_string(),
            pin_id: pin_id.to_string(),
            reason: format!(
                "referenced fixture '{}' is not a FixturePlate",
                eval_fix.name
            ),
        });
    };

    let Some(pin) = pins.iter().find(|p| p.id == pin_id) else {
        return Err(CamError::InvalidFixtureDatumPin {
            fixture_id: fixture_id.to_string(),
            pin_id: pin_id.to_string(),
            reason: format!(
                "referenced pin_id '{pin_id}' not found on fixture plate '{}'",
                eval_fix.name
            ),
        });
    };

    let pitch = grid_pitch.value_mm;
    if !pitch.is_finite() || pitch <= 1e-6 {
        return Err(CamError::InvalidFixture {
            fixture_name: eval_fix.name.clone(),
            reason: format!("field 'grid_pitch' must be finite and > 0 (got {pitch:.4} mm)"),
        });
    }
    let ox = origin_xy_wcs[0].value_mm;
    let oy = origin_xy_wcs[1].value_mm;
    let z_off = z_offset.value_mm;
    let protrusion = pin.protrusion.value_mm;
    if !ox.is_finite() || !oy.is_finite() || !z_off.is_finite() {
        return Err(CamError::InvalidFixture {
            fixture_name: eval_fix.name.clone(),
            reason: "FixturePlate origin_xy_wcs and z_offset must be finite".to_string(),
        });
    }
    if !protrusion.is_finite() || protrusion <= 1e-6 {
        return Err(CamError::InvalidFixture {
            fixture_name: eval_fix.name.clone(),
            reason: format!(
                "field 'pin.protrusion' must be finite and > 0 (got {protrusion:.4} mm)"
            ),
        });
    }

    let stock_rot_c = stock_rot_aabb.center();
    let plate_origin_rot = DVec2::new(stock_rot_c.x + ox, stock_rot_c.y + oy);
    let pin_xy_rot = grid_coord_to_xy_mm(plate_origin_rot, pitch, *hole_pattern, pin.grid);
    let plate_top_rot = z_top_ref.resolve_z_wcs(stock_rot_aabb) + z_off;
    let z_rot = match z_datum {
        PinWcsZDatum::StockTop => stock_rot_aabb.max.z,
        PinWcsZDatum::PlateTop => plate_top_rot,
        PinWcsZDatum::PinTop => plate_top_rot + protrusion,
        PinWcsZDatum::StockBottom => stock_rot_aabb.min.z,
    };
    Ok(DVec3::new(pin_xy_rot.x, pin_xy_rot.y, z_rot))
}

fn compute_probed_pin_datum_summary(
    setup: &Setup,
    model_aabb_wcs: &Aabb3,
    stock_aabb_wcs: &Aabb3,
    setup_eval: &EvalContext,
    fixture_plate_wcs_shift_xy_mm: DVec2,
) -> Option<ProbedPinDatumSummary> {
    let (fixture_idx, pin_id, z_datum, wcs_anchored_to_pin) = match &setup.wcs.origin {
        WcsOriginMode::FixtureDatumPin {
            fixture_id,
            pin_id,
            z_datum,
        } => {
            let f_idx = setup
                .fixtures
                .iter()
                .position(|f| f.enabled && f.id == *fixture_id)?;
            (f_idx, pin_id.as_str(), *z_datum, true)
        }
        other => {
            let found = setup.fixtures.iter().enumerate().find_map(|(idx, f)| {
                if !f.enabled {
                    return None;
                }
                if let FixtureKind::FixturePlate { pins, .. } = &f.kind {
                    pins.iter()
                        .find(|p| p.is_reference_datum)
                        .map(|p| (idx, p.id.as_str()))
                } else {
                    None
                }
            })?;
            let inferred_z = match other {
                WcsOriginMode::StockBoxPoint { anchor }
                | WcsOriginMode::ModelBoxPoint { anchor }
                    if anchor.z == AxisAnchor::Min =>
                {
                    PinWcsZDatum::StockBottom
                }
                _ => PinWcsZDatum::StockTop,
            };
            (found.0, found.1, inferred_z, false)
        }
    };

    let mut eval_fix = setup.fixtures[fixture_idx].clone();
    eval_fix.reevaluate(setup_eval);

    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        pins,
        ..
    } = &eval_fix.kind
    else {
        return None;
    };

    let pitch = grid_pitch.value_mm;
    let ox = origin_xy_wcs[0].value_mm;
    let oy = origin_xy_wcs[1].value_mm;
    if !pitch.is_finite() || pitch <= 1e-6 || !ox.is_finite() || !oy.is_finite() {
        return None;
    }

    let primary = pins.iter().find(|p| p.id == pin_id)?;
    let plate_origin_xy_wcs = DVec2::new(ox, oy) + fixture_plate_wcs_shift_xy_mm;
    let pin_xy_wcs = grid_coord_to_xy_mm(plate_origin_xy_wcs, pitch, *hole_pattern, primary.grid);

    let model_ctr = model_aabb_wcs.center();
    let stock_ctr = stock_aabb_wcs.center();

    let secondary_pins: Vec<ProbedSecondaryPinSummary> = pins
        .iter()
        .filter(|p| p.id != primary.id)
        .map(|other| {
            let other_xy =
                grid_coord_to_xy_mm(plate_origin_xy_wcs, pitch, *hole_pattern, other.grid);
            let delta = other_xy - pin_xy_wcs;
            ProbedSecondaryPinSummary {
                pin_id: other.id.clone(),
                pin_name: other.name.clone(),
                grid_coord: other.grid,
                pin_diameter_mm: other.diameter.value_mm,
                pin_xy_wcs_mm: [clean_zero(other_xy.x), clean_zero(other_xy.y)],
                delta_from_primary_xy_mm: [clean_zero(delta.x), clean_zero(delta.y)],
                distance_from_primary_mm: delta.length(),
                angle_from_primary_deg: clean_zero(delta.y.atan2(delta.x).to_degrees()),
            }
        })
        .collect();

    Some(ProbedPinDatumSummary {
        fixture_id: eval_fix.id,
        fixture_name: eval_fix.name,
        pin_id: primary.id.clone(),
        pin_name: primary.name.clone(),
        grid_coord: primary.grid,
        grid_pitch_mm: pitch,
        pin_diameter_mm: primary.diameter.value_mm,
        z_datum,
        wcs_anchored_to_pin,
        pin_xy_wcs_mm: [clean_zero(pin_xy_wcs.x), clean_zero(pin_xy_wcs.y)],
        wcs_origin_from_pin_xy_mm: [clean_zero(-pin_xy_wcs.x), clean_zero(-pin_xy_wcs.y)],
        part_center_from_pin_xy_mm: [
            clean_zero(model_ctr.x - pin_xy_wcs.x),
            clean_zero(model_ctr.y - pin_xy_wcs.y),
        ],
        stock_center_from_pin_xy_mm: [
            clean_zero(stock_ctr.x - pin_xy_wcs.x),
            clean_zero(stock_ctr.y - pin_xy_wcs.y),
        ],
        secondary_pins,
    })
}

fn compute_pure_2d_sheet_rot_aabb(
    setup_id: &str,
    sketches: &[SketchLayer],
    sheet_thickness_mm: f64,
    rot_frame: &RigidFrame3,
) -> Aabb3 {
    let mut xy = Aabb2::EMPTY;
    for sk in sketches {
        if let SketchAnchor::SetupXy {
            setup_id: sk_setup_id,
            ..
        } = &sk.anchor
            && sk.visible
            && (sk_setup_id == setup_id || sk_setup_id.is_empty())
        {
            let b = sk.exact_aabb();
            if b.is_valid() {
                xy.extend_point(b.min);
                xy.extend_point(b.max);
            }
        }
    }
    if !xy.is_valid() {
        for sk in sketches {
            if sk.visible {
                let b = sk.exact_aabb();
                if b.is_valid() {
                    xy.extend_point(b.min);
                    xy.extend_point(b.max);
                }
            }
        }
    }
    if !xy.is_valid() {
        xy = Aabb2 {
            min: DVec2::ZERO,
            max: DVec2::new(100.0, 100.0),
        };
    }
    let thick = sheet_thickness_mm.max(0.1);
    let mut aabb = Aabb3::EMPTY;
    for z in [-thick, 0.0] {
        for p2 in [
            xy.min,
            DVec2::new(xy.max.x, xy.min.y),
            xy.max,
            DVec2::new(xy.min.x, xy.max.y),
        ] {
            aabb.extend_point(rot_frame.world_to_local_point(DVec3::new(p2.x, p2.y, z)));
        }
    }
    aabb
}

/// Resolves the canonical 3D World [`RigidFrame3`] of a [`SketchLayer`] inside `setup`,
/// querying `doc` directly when anchored to a 3D planar B-Rep face ([`SketchAnchor::PlanarFace`]).
pub fn resolve_sketch_world_frame_with_doc(
    doc: &CadDocument,
    sketch: &SketchLayer,
    setup: &ResolvedSetup,
) -> RigidFrame3 {
    resolve_sketch_world_frame_inner(doc.has_3d_geometry(), Some(doc), sketch, setup)
}

/// Resolves the canonical 3D World [`RigidFrame3`] of a [`SketchLayer`] inside `setup`!
///
/// - Mapping `(x_sketch, y_sketch, 0.0)` via `frame.local_to_world_point(...)` yields the 3D World
///   point for viewport rendering and ray-plane hit testing.
/// - Mapping that 3D World point via `setup.frame.world_to_local_point(...)` yields the exact
///   Setup WCS `(x_wcs, y_wcs, z_wcs)` coordinate for CAM toolpaths!
pub fn resolve_sketch_world_frame(
    doc_has_bodies: bool,
    sketch: &SketchLayer,
    setup: &ResolvedSetup,
) -> RigidFrame3 {
    resolve_sketch_world_frame_inner(doc_has_bodies, None, sketch, setup)
}

fn resolve_sketch_world_frame_inner(
    doc_has_bodies: bool,
    doc: Option<&CadDocument>,
    sketch: &SketchLayer,
    setup: &ResolvedSetup,
) -> RigidFrame3 {
    match &sketch.anchor {
        SketchAnchor::SetupXy {
            plane_ref,
            z_offset,
            ..
        } => {
            let stock_aabb = setup.stock.aabb_wcs();
            let base_z_wcs = match plane_ref {
                SketchPlaneRef::StockTop => stock_aabb.max.z,
                SketchPlaneRef::ModelTop => setup.model_aabb_wcs.max.z,
                SketchPlaneRef::StockBottom => stock_aabb.min.z,
                SketchPlaneRef::WcsOrigin => 0.0,
            };
            let z_wcs = base_z_wcs + z_offset.value_mm;

            if !doc_has_bodies {
                // Pure-2D mode: `sketch` XY coordinates define the virtual sheet in rotated world XY!
                let rot_only = setup.frame.with_origin(DVec3::ZERO);
                let origin_rot = rot_only.world_to_local_point(setup.frame.origin_mm);
                let world_origin = setup.frame.local_to_world_point(DVec3::new(
                    -origin_rot.x,
                    -origin_rot.y,
                    z_wcs,
                ));
                setup.frame.with_origin(world_origin)
            } else {
                // Hybrid 3D STEP + SetupXY mode: `sketch` XY coordinates are anchored directly at Setup WCS `(0, 0)`!
                let world_origin = setup
                    .frame
                    .local_to_world_point(DVec3::new(0.0, 0.0, z_wcs));
                setup.frame.with_origin(world_origin)
            }
        }
        SketchAnchor::PlanarFace {
            face_binding,
            origin_mode,
            x_axis_clock_deg,
            z_offset,
            ..
        } => resolve_planar_face_sketch_frame(
            doc,
            face_binding,
            *origin_mode,
            *x_axis_clock_deg,
            z_offset.value_mm,
            setup,
        ),
    }
}

fn resolve_planar_face_sketch_frame(
    doc: Option<&CadDocument>,
    binding: &SketchFaceBinding,
    origin_mode: FaceSketchOriginMode,
    x_axis_clock_deg: f64,
    z_offset_mm: f64,
    setup: &ResolvedSetup,
) -> RigidFrame3 {
    let mut normal_world = binding.normal_world;
    let mut centroid_world = binding.centroid_world_mm;

    if let Some(cad_doc) = doc
        && let Some(face) = cad_doc.face(FaceId(binding.last_face_index))
        && let SurfaceKind::Plane { normal, .. } = face.surface
        && normal.dot(binding.normal_world.normalize_or_zero()) > 0.90
    {
        normal_world = normal;
        if let Some(live_bind) = cad_doc.bind_face(face.id) {
            centroid_world = live_bind.signature.centroid_mm;
        } else if face.aabb_mm.is_valid() {
            centroid_world = face.aabb_mm.center();
        }
    }

    let z_axis = normal_world.normalize_or_zero();
    let z_axis = if z_axis.length_squared() > 0.5 {
        z_axis
    } else {
        setup.frame.z_axis
    };

    // Choose deterministic in-plane reference `+X` axis: align with `setup.frame.x_axis` when
    // parallel to Setup XY, otherwise project world `+X` (or `+Y` when normal ≈ `±X`).
    let base_cand = if z_axis.dot(setup.frame.z_axis).abs() >= 0.999 {
        setup.frame.x_axis
    } else if z_axis.dot(DVec3::X).abs() < 0.9 {
        DVec3::X
    } else {
        DVec3::Y
    };
    let mut ref_x = (base_cand - z_axis * base_cand.dot(z_axis)).normalize_or_zero();
    if ref_x.length_squared() < 0.5 {
        let alt = if z_axis.dot(DVec3::Y).abs() < 0.9 {
            DVec3::Y
        } else {
            DVec3::Z
        };
        ref_x = (alt - z_axis * alt.dot(z_axis)).normalize_or_zero();
    }
    let ref_y = z_axis.cross(ref_x).normalize_or_zero();
    let (sin_c, cos_c) = x_axis_clock_deg.to_radians().sin_cos();
    let x_axis = (ref_x * cos_c + ref_y * sin_c).normalize_or_zero();
    let y_axis = z_axis.cross(x_axis).normalize_or_zero();

    let base_origin = match origin_mode {
        FaceSketchOriginMode::FaceCentroid => centroid_world,
        FaceSketchOriginMode::SetupWcsProjected => {
            setup.frame.origin_mm + z_axis * (centroid_world - setup.frame.origin_mm).dot(z_axis)
        }
    };
    let origin_mm = base_origin + z_axis * z_offset_mm;

    let _ = y_axis;
    RigidFrame3::from_z_and_x_hint(origin_mm, z_axis, Some(x_axis), false, false, 0)
        .unwrap_or_else(|_| setup.frame.with_origin(origin_mm))
}

/// Converts a CAD-kernel-independent [`SketchFaceBinding`] into a [`SelectionBinding`] (`PlanarFace`).
pub fn sketch_face_to_cad_binding(b: &SketchFaceBinding) -> SelectionBinding {
    SelectionBinding {
        model_id: None,
        body_id: BodyId(b.body_id),
        last_index: b.last_face_index,
        signature: GeometricSignature {
            kind: EntitySignatureKind::PlanarFace,
            normal_or_axis: b.normal_world,
            centroid_mm: b.centroid_world_mm,
            characteristic_measure: b.area_mm2,
            aabb_mm: b.aabb_mm,
        },
    }
}

/// Converts a planar [`SelectionBinding`] (`chip-cad`) into a serializable [`SketchFaceBinding`].
pub fn cad_binding_to_sketch_face(b: &SelectionBinding) -> SketchFaceBinding {
    SketchFaceBinding {
        body_id: b.body_id.0,
        last_face_index: b.last_index,
        normal_world: b.signature.normal_or_axis,
        centroid_world_mm: b.signature.centroid_mm,
        area_mm2: b.signature.characteristic_measure,
        aabb_mm: b.signature.aabb_mm,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::{CadKernel, ModelTransform, MonstertruckKernel, SurfaceKind};
    use chip_fixtures::sample_multi_feature_bracket_step;
    use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, approx_eq};

    use super::*;
    use crate::{
        selection::{GeometrySelectionItem, extract_selection_features},
        wcs::{WcsAxisRef, WcsFeaturePointRef, WcsOrientationMode},
    };

    #[test]
    fn setup_model_transform_math_invariants_and_validation() {
        // Identity defaults
        let default_setup = Setup::new("s1", "Op 1", WorkOffsetSlot::G54);
        assert!(default_setup.model_transform.is_identity());
        assert_eq!(
            default_setup.model_transform.to_rigid_frame(),
            RigidFrame3::IDENTITY
        );

        // Non-finite and zero-axis inputs are rejected with `CamError::InvalidParameter`
        let nan_pose = SetupModelTransform::with_euler_deg([f64::NAN, 0.0, 0.0], [0.0; 3]);
        assert!(matches!(
            nan_pose.validate(),
            Err(CamError::InvalidParameter { .. })
        ));
        assert!(matches!(
            SetupModelTransform::IDENTITY.rotated_axis_angle_deg(DVec3::ZERO, 45.0, DVec3::ZERO),
            Err(CamError::InvalidParameter { .. })
        ));
        assert!(matches!(
            SetupModelTransform::IDENTITY.rotated_axis_angle_deg(
                DVec3::X,
                f64::INFINITY,
                DVec3::ZERO
            ),
            Err(CamError::InvalidParameter { .. })
        ));
        assert!(matches!(
            SetupModelTransform::IDENTITY.aligned_edge_to_axis(DVec3::Z, DVec3::X, DVec3::ZERO),
            Err(CamError::InvalidParameter { .. })
        ));

        // Arbitrary diagonal axis-angle preserves orthonormality, pivot invariance, and Euler roundtrip
        let pivot = DVec3::new(12.5, -7.25, 4.0);
        let diag = SetupModelTransform::IDENTITY
            .rotated_axis_angle_deg(DVec3::new(1.0, 1.0, 1.0), 37.5, pivot)
            .unwrap();
        let r = diag.rotation_matrix();
        assert!((r.determinant() - 1.0).abs() < 1e-12);
        assert!((r.transpose() * r - DMat3::IDENTITY).abs_diff_eq(DMat3::ZERO, 1e-12));
        assert!(diag.to_rigid_frame().is_orthonormal_right_handed(1e-12));
        assert!((diag.transform_point(pivot) - pivot).length() < 1e-9);
        assert!(
            (diag.to_dmat4() * diag.inverse_dmat4() - DMat4::IDENTITY)
                .abs_diff_eq(DMat4::ZERO, 1e-12)
        );

        let rebuilt = SetupModelTransform::with_euler_deg(diag.rotate_deg, diag.translate_mm);
        let r2 = rebuilt.rotation_matrix();
        assert!((r2 - r).abs_diff_eq(DMat3::ZERO, 1e-12));

        // Lay flat maps tilted & +Z normals to -Z
        for n in [DVec3::Z, DVec3::Y, DVec3::new(0.4, -0.7, 0.59).normalize()] {
            let flat = SetupModelTransform::IDENTITY.laid_flat_normal_to_neg_z(n, pivot);
            assert!(flat.transform_dir(n).dot(DVec3::NEG_Z) > 1.0 - 1e-9);
        }

        // Edge alignment to +X / +Y preserves +Z
        let edge_dir = DVec3::new(0.6, 0.8, 0.2);
        let aligned_x = SetupModelTransform::IDENTITY
            .aligned_edge_to_axis(edge_dir, DVec3::X, pivot)
            .unwrap();
        let mapped_x = aligned_x.transform_dir(edge_dir);
        assert!(mapped_x.x > 0.0 && mapped_x.y.abs() < 1e-12);
        assert!(approx_eq(mapped_x.z, edge_dir.z, 1e-12));
        assert!((aligned_x.transform_dir(DVec3::Z) - DVec3::Z).length() < 1e-12);

        let aligned_y = SetupModelTransform::IDENTITY
            .aligned_edge_to_axis(edge_dir, DVec3::Y, pivot)
            .unwrap();
        let mapped_y = aligned_y.transform_dir(edge_dir);
        assert!(mapped_y.y > 0.0 && mapped_y.x.abs() < 1e-12);
        assert!(approx_eq(mapped_y.z, edge_dir.z, 1e-12));

        // Quick AABB placement helpers
        let box_aabb = Aabb3::new(DVec3::new(10.0, -30.0, 5.0), DVec3::new(50.0, 10.0, 25.0));
        let centered = SetupModelTransform::IDENTITY.centered_xy_for_aabb(box_aabb);
        assert!(approx_eq(centered.translate_mm[0], -30.0, 1e-9));
        assert!(approx_eq(centered.translate_mm[1], 10.0, 1e-9));
        let dropped = centered.dropped_bottom_to_z0_for_aabb(box_aabb);
        assert!(approx_eq(dropped.translate_mm[2], -5.0, 1e-9));
        let top_z0 = centered.aligned_top_to_z0_for_aabb(box_aabb);
        assert!(approx_eq(top_z0.translate_mm[2], -25.0, 1e-9));
    }

    #[test]
    fn zero_copy_setup_model_transform_matches_cloned_transformed_cad_document() {
        let step = sample_multi_feature_bracket_step(false).unwrap();
        let raw_doc = MonstertruckKernel
            .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();

        let rot_deg = [45.0, 30.0, 15.0];
        let move_mm = [20.0, -10.0, 5.0];
        let pose = SetupModelTransform::with_euler_deg(rot_deg, move_mm);

        // Reference: physically transform a cloned CadDocument by the same rigid SE(3) matrix
        let transformed_doc = raw_doc.transformed(&ModelTransform {
            translate_mm: move_mm,
            rotate_deg: rot_deg,
            scale: [1.0, 1.0, 1.0],
            mirror_x: false,
        });

        // 1. ModelOrientation + StockBoxPoint
        let mut s_pose = Setup::new("s_pose", "Posed Zero-Copy", WorkOffsetSlot::G54);
        s_pose.model_transform = pose;
        let rs_pose = s_pose
            .resolve_immutable(&raw_doc, DisplayUnit::Millimeter)
            .unwrap();

        let s_ref = Setup::new("s_ref", "Reference Transformed", WorkOffsetSlot::G54);
        let rs_ref = s_ref
            .resolve_immutable(&transformed_doc, DisplayUnit::Millimeter)
            .unwrap();

        assert!((rs_pose.model_aabb_wcs.min - rs_ref.model_aabb_wcs.min).length() < 1e-5);
        assert!((rs_pose.model_aabb_wcs.max - rs_ref.model_aabb_wcs.max).length() < 1e-5);
        assert!((rs_pose.stock.aabb_wcs().min - rs_ref.stock.aabb_wcs().min).length() < 1e-5);
        assert!((rs_pose.stock.aabb_wcs().max - rs_ref.stock.aabb_wcs().max).length() < 1e-5);
        let wcs_posed = rs_pose.wcs_frame_posed();
        assert!((wcs_posed.origin_mm - rs_ref.frame.origin_mm).length() < 1e-5);
        assert!((wcs_posed.x_axis - rs_ref.frame.x_axis).length() < 1e-9);
        assert!((wcs_posed.y_axis - rs_ref.frame.y_axis).length() < 1e-9);
        assert!((wcs_posed.z_axis - rs_ref.frame.z_axis).length() < 1e-9);

        // 2. SelectXYPlane + SelectedCadFeature(HoleAxisCenter) + feature extraction equivalence
        let top_face = raw_doc
            .faces
            .iter()
            .find(|f| matches!(f.surface, SurfaceKind::Plane { normal, origin_mm } if normal.z > 0.99 && origin_mm.z > 19.5))
            .unwrap();
        let hole_face = raw_doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Cylinder {
                        is_internal: true,
                        ..
                    }
                )
            })
            .unwrap();

        let mut s_feat_pose = Setup::new("s_feat_pose", "Feat Pose", WorkOffsetSlot::G55);
        s_feat_pose.model_transform = pose;
        s_feat_pose.wcs.orientation = WcsOrientationMode::SelectZAndX {
            z_ref: WcsAxisRef::FaceAxis(raw_doc.bind_face(top_face.id).unwrap()),
            flip_z: false,
            x_ref: None,
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
        s_feat_pose.wcs.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::HoleAxisCenter {
                hole_face: raw_doc.bind_face(hole_face.id).unwrap(),
                top_rim: true,
            },
        };
        let rs_feat_pose = s_feat_pose
            .resolve_immutable(&raw_doc, DisplayUnit::Millimeter)
            .unwrap();

        let mut s_feat_ref = Setup::new("s_feat_ref", "Feat Ref", WorkOffsetSlot::G55);
        s_feat_ref.wcs.orientation = WcsOrientationMode::SelectZAndX {
            z_ref: WcsAxisRef::FaceAxis(transformed_doc.bind_face(top_face.id).unwrap()),
            flip_z: false,
            x_ref: None,
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
        s_feat_ref.wcs.origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::HoleAxisCenter {
                hole_face: transformed_doc.bind_face(hole_face.id).unwrap(),
                top_rim: true,
            },
        };
        let rs_feat_ref = s_feat_ref
            .resolve_immutable(&transformed_doc, DisplayUnit::Millimeter)
            .unwrap();

        assert!((rs_feat_pose.model_aabb_wcs.min - rs_feat_ref.model_aabb_wcs.min).length() < 1e-4);
        assert!((rs_feat_pose.model_aabb_wcs.max - rs_feat_ref.model_aabb_wcs.max).length() < 1e-4);

        let sum_pose = extract_selection_features(
            &raw_doc,
            &rs_feat_pose,
            &[GeometrySelectionItem::PlanarFace {
                binding: raw_doc.bind_face(top_face.id).unwrap(),
            }],
        )
        .unwrap();
        let sum_ref = extract_selection_features(
            &transformed_doc,
            &rs_feat_ref,
            &[GeometrySelectionItem::PlanarFace {
                binding: transformed_doc.bind_face(top_face.id).unwrap(),
            }],
        )
        .unwrap();
        assert!(approx_eq(
            sum_pose.inferred_top_z_wcs,
            sum_ref.inferred_top_z_wcs,
            1e-4
        ));
        assert!(approx_eq(
            sum_pose.inferred_bottom_z_wcs,
            sum_ref.inferred_bottom_z_wcs,
            1e-4
        ));
    }

    #[test]
    fn setup_part_placement_mirrored_posed_aabb_matches_composed_document() {
        use std::collections::BTreeMap;
        use std::sync::Arc;

        use chip_cad::{
            ComposedPartInput, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind, PartKey,
            SolidBody, TriangleMeshBody,
        };

        fn make_offset_box_doc(body_id: BodyId, min: DVec3, max: DVec3) -> CadDocument {
            let vertices_mm = vec![
                DVec3::new(min.x, min.y, min.z),
                DVec3::new(max.x, min.y, min.z),
                DVec3::new(max.x, max.y, min.z),
                DVec3::new(min.x, max.y, min.z),
                DVec3::new(min.x, min.y, max.z),
                DVec3::new(max.x, min.y, max.z),
                DVec3::new(max.x, max.y, max.z),
                DVec3::new(min.x, max.y, max.z),
            ];
            let tris = [
                [0, 2, 1],
                [0, 3, 2],
                [4, 5, 6],
                [4, 6, 7],
                [0, 1, 5],
                [0, 5, 4],
                [2, 3, 7],
                [2, 7, 6],
                [0, 4, 7],
                [0, 7, 3],
                [1, 2, 6],
                [1, 6, 5],
            ]
            .into_iter()
            .map(|indices| {
                let a = vertices_mm[indices[0] as usize];
                let b = vertices_mm[indices[1] as usize];
                let c = vertices_mm[indices[2] as usize];
                MeshTriangle {
                    indices,
                    normal: (b - a).cross(c - a).normalize_or_zero(),
                    aabb: Aabb3::from_points([a, b, c]),
                }
            })
            .collect();
            let aabb = Aabb3::new(min, max);
            let ext = max - min;
            let mut doc = CadDocument::empty();
            doc.aabb_mm = aabb;
            doc.bodies.push(SolidBody {
                id: body_id,
                name: format!("Body_{}", body_id.0),
                step_entity_id: None,
                occurrence_key: None,
                faces: Vec::new(),
                edges: Vec::new(),
                aabb_mm: aabb,
            });
            doc.meshes.push(TriangleMeshBody {
                id: body_id,
                name: format!("Body_{}", body_id.0),
                format: MeshFormat::StlAscii,
                detected_unit: Some(MeshUnitKind::Millimeter),
                applied_unit: MeshUnitKind::Millimeter,
                vertices_mm,
                triangles: tris,
                aabb_mm: aabb,
                diagnostics: MeshDiagnostics {
                    raw_triangle_count: 12,
                    valid_triangle_count: 12,
                    degenerate_triangles_removed: 0,
                    welded_vertex_count: 8,
                    open_boundary_edges: 0,
                    non_manifold_edges: 0,
                    is_watertight: true,
                    signed_volume_mm3: ext.x * ext.y * ext.z,
                },
            });
            doc
        }

        // Asymmetric box in +X/+Y so mirror_x and mirror_y move the AABB dramatically.
        let doc = make_offset_box_doc(
            BodyId(0),
            DVec3::new(10.0, 5.0, 0.0),
            DVec3::new(40.0, 25.0, 12.0),
        );
        let mut owned_map = BTreeMap::new();
        owned_map.insert("part_a".to_string(), doc.clone());
        let mut arc_map = BTreeMap::new();
        arc_map.insert("part_a".to_string(), Arc::new(doc.clone()));

        let xf = SetupModelTransform::with_euler_deg([0.0, 0.0, 30.0], [25.0, -15.0, 4.0]);

        for (mirror_x, mirror_y) in [(false, false), (true, false), (false, true), (true, true)] {
            let pl = SetupPartPlacement {
                model_id: "part_a".to_string(),
                transform: xf,
                mirror_x,
                mirror_y,
                ..SetupPartPlacement::default()
            };
            let aabb_doc = pl.posed_aabb_for_own_body(&doc);
            let aabb_owned = pl.posed_aabb_in_map(&owned_map);
            let aabb_arc = pl.posed_aabb_in_map(&arc_map);
            assert!((aabb_doc.min - aabb_owned.min).length() < 1e-9);
            assert!((aabb_doc.max - aabb_owned.max).length() < 1e-9);
            assert!((aabb_doc.min - aabb_arc.min).length() < 1e-9);
            assert!((aabb_doc.max - aabb_arc.max).length() < 1e-9);

            let composed = CadDocument::compose(&[ComposedPartInput {
                key: PartKey::whole_model("part_a"),
                display_name: "part_a".to_string(),
                doc: &doc,
                body_filter: None,
                transform: xf.to_rigid_frame(),
                mirror_x,
                mirror_y,
            }]);
            assert!(
                (aabb_doc.min - composed.doc.aabb_mm.min).length() < 1e-6,
                "min mismatch for mirror=({mirror_x},{mirror_y}): {:?} vs {:?}",
                aabb_doc.min,
                composed.doc.aabb_mm.min
            );
            assert!(
                (aabb_doc.max - composed.doc.aabb_mm.max).length() < 1e-6,
                "max mismatch for mirror=({mirror_x},{mirror_y}): {:?} vs {:?}",
                aabb_doc.max,
                composed.doc.aabb_mm.max
            );
        }

        // Verify non-contiguous BodyId lookup via `body_index: Some(7)`
        let mut multi_doc = make_offset_box_doc(
            BodyId(2),
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 10.0, 10.0),
        );
        let second = make_offset_box_doc(
            BodyId(7),
            DVec3::new(50.0, 10.0, 0.0),
            DVec3::new(70.0, 20.0, 5.0),
        );
        multi_doc.bodies.extend(second.bodies);
        multi_doc.meshes.extend(second.meshes);
        multi_doc.aabb_mm = Aabb3::new(DVec3::new(0.0, 0.0, 0.0), DVec3::new(70.0, 20.0, 10.0));

        let body7_pl = SetupPartPlacement {
            model_id: "multi".to_string(),
            body_index: Some(7),
            mirror_x: true,
            transform: SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]),
            ..SetupPartPlacement::default()
        };
        let b7_aabb = body7_pl.posed_aabb_for_own_body(&multi_doc);
        // Body 7 X in [50, 70] -> mirror_x -> [-70, -50] -> +100 -> [30, 50]
        assert!(approx_eq(b7_aabb.min.x, 30.0, 1e-9));
        assert!(approx_eq(b7_aabb.max.x, 50.0, 1e-9));
        assert!(approx_eq(b7_aabb.min.y, 10.0, 1e-9));
        assert!(approx_eq(b7_aabb.max.y, 20.0, 1e-9));
    }
}
