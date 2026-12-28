//! Canonical Setup resolution readout query handler (`ProjectQuery::InspectSetup`, Part A3).

use std::collections::BTreeMap;

use chip_cad::CadDocument;
use chip_cam::{
    FixtureKind, ProbedPinDatumSummary, ResolvedStockGeometry, RotaryAxisKind, RotaryDriveMode,
    WcsOriginMode, WorkOffsetSlot, resolve_setup_fixtures, rotary_chuck_guard_u,
    rotary_tailstock_guard_u,
};
use chip_math::Aabb3;
use serde::{Deserialize, Serialize};

use crate::document::ProjectDocument;

use super::{QueryContext, QueryError, get_setup, resolve_effective_cad_for_setup};

/// Resolved 4th-axis rotary envelope summary inside [`SetupInspectionReport`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupRotaryInspection {
    pub axis: RotaryAxisKind,
    pub drive_mode: RotaryDriveMode,
    pub center_wcs: [f64; 3],
    pub stock_outer_radius_mm: f64,
    pub clearance_radius_mm: f64,
    pub retract_radius_mm: f64,
    pub stock_u_min: f64,
    pub stock_u_max: f64,
    pub chuck_guard_u_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailstock_guard_u_mm: Option<f64>,
    #[serde(default)]
    pub chuck_u_min: f64,
    #[serde(default)]
    pub chuck_u_max: f64,
    #[serde(default)]
    pub chuck_radius_mm: f64,
}

/// Summary of one configured workholding fixture in a Setup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupFixtureSummary {
    pub id: String,
    pub name: String,
    pub kind_label: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aabb_min_wcs: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aabb_max_wcs: Option<[f64; 3]>,
}

/// Complete canonical resolved Setup readout (Part A3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupInspectionReport {
    pub setup_idx: usize,
    pub setup_id: String,
    pub setup_name: String,
    pub wcs_slot: WorkOffsetSlot,
    pub post_profile: String,
    pub wcs_origin_world_mm: [f64; 3],
    pub wcs_x_axis: [f64; 3],
    pub wcs_y_axis: [f64; 3],
    pub wcs_z_axis: [f64; 3],
    pub model_aabb_min_wcs: [f64; 3],
    pub model_aabb_max_wcs: [f64; 3],
    pub model_size_mm: [f64; 3],
    pub stock_kind: String,
    pub stock_aabb_min_wcs: [f64; 3],
    pub stock_aabb_max_wcs: [f64; 3],
    pub stock_size_mm: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_cylinder_radius_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_cylinder_length_mm: Option<f64>,
    pub clearance_z_wcs: f64,
    pub retract_z_wcs: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary: Option<SetupRotaryInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probed_pin_datum: Option<ProbedPinDatumSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixture_plate_wcs_shift_xy_mm: Option<[f64; 2]>,
    pub placement_count: usize,
    pub enabled_fixture_count: usize,
    pub operation_count: usize,
    pub fixtures: Vec<SetupFixtureSummary>,
}

pub(crate) fn handle_inspect_setup(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    setup_idx: usize,
) -> Result<SetupInspectionReport, QueryError> {
    let setup = get_setup(doc, setup_idx)?;
    let cad = resolve_effective_cad_for_setup(doc, setup_idx, ctx);
    let resolved = setup
        .resolve_with_sketches(&cad, &doc.sketches, doc.display_units)
        .map_err(|e| QueryError::SetupResolutionFailed {
            setup_id: setup.id.clone(),
            reason: e.to_string(),
        })?;

    let stock_aabb = resolved.stock.aabb_wcs();
    let (m_min, m_max, m_sz) = aabb3_parts(resolved.model_aabb_wcs);
    let (s_min, s_max, s_sz) = aabb3_parts(stock_aabb);
    let (stock_kind, cyl_r, cyl_len) = match resolved.stock {
        ResolvedStockGeometry::Box { .. } => {
            if resolved.stock.is_axis_aligned() {
                ("box".to_string(), None, None)
            } else {
                ("oriented_box".to_string(), None, None)
            }
        }
        ResolvedStockGeometry::Cylinder {
            radius_mm,
            min_axial_mm,
            max_axial_mm,
            ..
        } => {
            let kind = if resolved.stock.is_axis_aligned() {
                "cylinder"
            } else {
                "oriented_cylinder"
            };
            (
                kind.to_string(),
                Some(radius_mm),
                Some((max_axial_mm - min_axial_mm).abs()),
            )
        }
    };

    let rotary = resolved.rotary.map(|rot| SetupRotaryInspection {
        axis: rot.axis,
        drive_mode: setup.rotary.mode,
        center_wcs: [rot.center_wcs.x, rot.center_wcs.y, rot.center_wcs.z],
        stock_outer_radius_mm: rot.stock_outer_radius_mm,
        clearance_radius_mm: rot.clearance_radius_mm,
        retract_radius_mm: rot.clearance_radius_mm,
        stock_u_min: rot.stock_u_min,
        stock_u_max: rot.stock_u_max,
        chuck_guard_u_mm: rotary_chuck_guard_u(&rot, 0.0),
        tailstock_guard_u_mm: rotary_tailstock_guard_u(&rot, 0.0),
        chuck_u_min: rot.chuck_u_min,
        chuck_u_max: rot.chuck_u_max,
        chuck_radius_mm: rot.chuck_radius_mm,
    });

    // Resolve enabled fixtures to attach exact WCS AABBs
    let fixture_docs: BTreeMap<String, CadDocument> = if setup
        .fixtures
        .iter()
        .any(|f| f.enabled && matches!(f.kind, FixtureKind::ImportedModel { .. }))
    {
        doc.load_fixture_cad_documents(ctx.project_dir)
    } else {
        BTreeMap::new()
    };
    let resolved_fixtures = resolve_setup_fixtures(setup, &resolved, doc.display_units, |id| {
        fixture_docs.get(id)
    })
    .unwrap_or_default();

    let fixtures: Vec<SetupFixtureSummary> = setup
        .fixtures
        .iter()
        .map(|f| {
            let rf = resolved_fixtures.iter().find(|r| r.fixture_id == f.id);
            let (fmin, fmax) = rf
                .filter(|r| r.aabb_wcs.is_valid())
                .map_or((None, None), |r| {
                    (
                        Some([r.aabb_wcs.min.x, r.aabb_wcs.min.y, r.aabb_wcs.min.z]),
                        Some([r.aabb_wcs.max.x, r.aabb_wcs.max.y, r.aabb_wcs.max.z]),
                    )
                });
            SetupFixtureSummary {
                id: f.id.clone(),
                name: f.name.clone(),
                kind_label: f.kind.label().to_string(),
                enabled: f.enabled,
                aabb_min_wcs: fmin,
                aabb_max_wcs: fmax,
            }
        })
        .collect();

    let f = resolved.wcs_frame_posed();
    let fixture_plate_wcs_shift_xy_mm =
        if matches!(setup.wcs.origin, WcsOriginMode::FixtureDatumPin { .. })
            || resolved.fixture_plate_wcs_shift_xy_mm.length_squared() > 0.0
        {
            Some([
                resolved.fixture_plate_wcs_shift_xy_mm.x,
                resolved.fixture_plate_wcs_shift_xy_mm.y,
            ])
        } else {
            None
        };
    Ok(SetupInspectionReport {
        setup_idx,
        setup_id: setup.id.clone(),
        setup_name: setup.name.clone(),
        wcs_slot: setup.wcs_slot,
        post_profile: setup.post_profile.clone(),
        wcs_origin_world_mm: [f.origin_mm.x, f.origin_mm.y, f.origin_mm.z],
        wcs_x_axis: [f.x_axis.x, f.x_axis.y, f.x_axis.z],
        wcs_y_axis: [f.y_axis.x, f.y_axis.y, f.y_axis.z],
        wcs_z_axis: [f.z_axis.x, f.z_axis.y, f.z_axis.z],
        model_aabb_min_wcs: m_min,
        model_aabb_max_wcs: m_max,
        model_size_mm: m_sz,
        stock_kind,
        stock_aabb_min_wcs: s_min,
        stock_aabb_max_wcs: s_max,
        stock_size_mm: s_sz,
        stock_cylinder_radius_mm: cyl_r,
        stock_cylinder_length_mm: cyl_len,
        clearance_z_wcs: resolved.clearance_z_wcs,
        retract_z_wcs: resolved.retract_z_wcs,
        rotary,
        probed_pin_datum: resolved.probed_pin_datum,
        fixture_plate_wcs_shift_xy_mm,
        placement_count: setup.part_placements.iter().filter(|p| p.included).count(),
        enabled_fixture_count: setup.fixtures.iter().filter(|f| f.enabled).count(),
        operation_count: setup.operations.len(),
        fixtures,
    })
}

pub(crate) fn aabb3_parts(b: Aabb3) -> ([f64; 3], [f64; 3], [f64; 3]) {
    if b.is_valid() {
        let s = b.size();
        (
            [b.min.x, b.min.y, b.min.z],
            [b.max.x, b.max.y, b.max.z],
            [s.x, s.y, s.z],
        )
    } else {
        ([0.0; 3], [0.0; 3], [0.0; 3])
    }
}
