//! Simulation parity helpers for `chip-mcp`'s `simulate` tool:
//! - Argument parsers for legacy `probe_rays` and `rotary_u_zones` payloads
//! - Volumetric initial-stock-from-part simulation
//! - Workspace-scoped JSON CL-data bundle loading
//! - Binary STL stock mesh export
//! - JSON response projection backed directly by [`chip_sim::SimulationMetricsReport`] and
//!   [`chip_project::ProjectQuery::ProbeSimulatedStock`] (zero duplicated stock probers).

use std::{collections::BTreeMap, path::Path, sync::Arc};

use chip_cad::{CadDocument, encode_binary_stl};
use chip_cam::{FixtureKind, GeneratedToolpath, resolve_setup_fixtures};
use chip_math::DVec3;
use chip_project::{
    ProjectDocument, ToolpathCache, collect_ready_setup_operations, compute_operation_input_hash,
    resolve_setup_kinematics,
};
use chip_sim::{
    SetupSimulationInput, SetupSimulationResult, SimComputeBackendChoice, SimEngineKind,
    SimMeshOptions, SimOperationInput, SimResolution, SimStockColorMode, SimulationMetricsReport,
    SmoothPreviewReport, TabVerificationReport, extract_tridexel_target_from_cad,
    run_setup_simulation, stock_shape_spec_from_cam,
};
use chip_stock::{RotaryUZoneSpec, RotaryUZonesReport, StockRayProbeReport, TriDexelStock};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{McpSessionContext, backplot::resolve_workspace_scoped_input_path};

fn parse_vec3_value(val: &Value, field: &str) -> Result<DVec3, String> {
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{field}' must be a 3-element number array [x, y, z]"))?;
    if arr.len() != 3 {
        return Err(format!("'{field}' must have exactly 3 elements"));
    }
    let mut out = [0.0_f64; 3];
    for (i, item) in arr.iter().enumerate() {
        let v = item
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| format!("'{field}[{i}]' must be a finite number"))?;
        out[i] = v;
    }
    Ok(DVec3::new(out[0], out[1], out[2]))
}

pub(crate) fn parse_probe_rays_arg(args: &Value) -> Result<Vec<(DVec3, DVec3)>, String> {
    let Some(val) = args.get("probe_rays") else {
        return Ok(Vec::new());
    };
    let arr = val
        .as_array()
        .ok_or_else(|| "'probe_rays' must be an array of {origin, dir} objects".to_string())?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, entry) in arr.iter().enumerate() {
        let origin_v = entry
            .get("origin")
            .or_else(|| entry.get("origin_wcs"))
            .ok_or_else(|| format!("probe_rays[{i}] missing 'origin'"))?;
        let dir_v = entry
            .get("dir")
            .or_else(|| entry.get("dir_wcs"))
            .ok_or_else(|| format!("probe_rays[{i}] missing 'dir'"))?;
        let origin = parse_vec3_value(origin_v, &format!("probe_rays[{i}].origin"))?;
        let dir = parse_vec3_value(dir_v, &format!("probe_rays[{i}].dir"))?;
        let len = dir.length();
        if len <= 1e-12 {
            return Err(format!(
                "[zero-length-ray] probe_rays[{i}].dir cannot be a zero vector"
            ));
        }
        out.push((origin, dir / len));
    }
    Ok(out)
}

pub(crate) fn parse_rotary_u_zones_value(val: &Value) -> Result<Vec<RotaryUZoneSpec>, String> {
    let arr = val.as_array().ok_or_else(|| {
        "'rotary_u_zones' must be an array of {u_min_mm, u_max_mm} objects".to_string()
    })?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, entry) in arr.iter().enumerate() {
        let (u_min_mm, u_max_mm) = if let Some(pair) = entry.as_array() {
            if pair.len() != 2 {
                return Err(format!("rotary_u_zones[{i}] array must have 2 elements"));
            }
            let lo = pair[0]
                .as_f64()
                .ok_or_else(|| format!("rotary_u_zones[{i}][0] must be a number"))?;
            let hi = pair[1]
                .as_f64()
                .ok_or_else(|| format!("rotary_u_zones[{i}][1] must be a number"))?;
            (lo, hi)
        } else {
            let lo = entry
                .get("u_min_mm")
                .or_else(|| entry.get("u_min"))
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("rotary_u_zones[{i}] missing finite 'u_min_mm'"))?;
            let hi = entry
                .get("u_max_mm")
                .or_else(|| entry.get("u_max"))
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("rotary_u_zones[{i}] missing finite 'u_max_mm'"))?;
            (lo, hi)
        };
        if !u_min_mm.is_finite() || !u_max_mm.is_finite() || u_min_mm > u_max_mm {
            return Err(format!(
                "rotary_u_zones[{i}] requires finite u_min_mm <= u_max_mm (got {u_min_mm}, {u_max_mm})"
            ));
        }
        out.push(RotaryUZoneSpec { u_min_mm, u_max_mm });
    }
    Ok(out)
}

pub(crate) fn parse_rotary_u_zones_arg(args: &Value) -> Result<Vec<RotaryUZoneSpec>, String> {
    let Some(val) = args.get("rotary_u_zones") else {
        return Ok(Vec::new());
    };
    parse_rotary_u_zones_value(val)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn simulate_setup_from_part_solid(
    proj_doc: &ProjectDocument,
    setup_idx: usize,
    cad_doc: &CadDocument,
    proj_dir: Option<&Path>,
    cache: &ToolpathCache,
    cad_revision: u64,
    resolution: SimResolution,
    backend_choice: SimComputeBackendChoice,
    verify_config: chip_sim::SimVerificationConfig,
    surface_finish: bool,
) -> Result<SetupSimulationResult, String> {
    let setup = proj_doc
        .setups
        .get(setup_idx)
        .ok_or_else(|| format!("invalid setup index {setup_idx}"))?;
    let resolved = setup
        .resolve_with_sketches(cad_doc, &proj_doc.sketches, proj_doc.display_units)
        .map_err(|e| format!("failed to resolve setup '{}': {e}", setup.name))?;
    let template =
        TriDexelStock::from_stock_spec(&stock_shape_spec_from_cam(&resolved.stock), resolution)
            .map_err(|e| format!("failed to allocate TriDexel template stock: {e}"))?;
    let init_stock =
        extract_tridexel_target_from_cad(cad_doc, &resolved, &setup.target_bodies, &template)
            .ok_or_else(|| {
                "cannot initialize stock from part: no valid 3D target part solid found".to_string()
            })?;
    let ready = collect_ready_setup_operations(proj_doc, setup_idx, cache, cad_revision);
    let sim_ops: Vec<SimOperationInput<'_>> = ready
        .iter()
        .map(|item| SimOperationInput::from_operation(item.op, item.tool, item.toolpath.as_ref()))
        .collect();

    let resolved_fixtures = if setup.fixtures.iter().any(|f| f.enabled) {
        let needs_imported = setup
            .fixtures
            .iter()
            .any(|f| f.enabled && matches!(f.kind, FixtureKind::ImportedModel { .. }));
        let fixture_docs: BTreeMap<String, CadDocument> = if needs_imported {
            proj_doc.load_fixture_cad_documents(proj_dir)
        } else {
            BTreeMap::new()
        };
        resolve_setup_fixtures(setup, &resolved, proj_doc.display_units, |id| {
            fixture_docs.get(id)
        })
        .map_err(|e| format!("failed to resolve fixtures: {e}"))?
    } else {
        Vec::new()
    };

    let material = proj_doc.effective_workpiece_material();
    let mut input = SetupSimulationInput::new(cad_doc, &resolved, &sim_ops);
    input.target_bodies = &setup.target_bodies;
    input.fixtures = &resolved_fixtures;
    input.resolution = resolution;
    input.engine = SimEngineKind::TriDexel;
    input.backend_choice = backend_choice;
    input.verify_config = verify_config;
    input.kinematics = resolve_setup_kinematics(proj_doc, setup_idx, proj_dir);
    input.initial_stock = Some(&init_stock);
    input.evaluate_surface_finish = surface_finish;
    input.workpiece_material = Some(&material);

    run_setup_simulation(&input).map_err(|e| format!("simulation from part solid failed: {e}"))
}

#[derive(Debug, Deserialize)]
struct ClBundleOpEntry {
    #[serde(default)]
    op_id: String,
    toolpath: GeneratedToolpath,
}

#[derive(Debug, Deserialize)]
struct ClBundleFile {
    operations: BTreeMap<String, ClBundleOpEntry>,
}

pub(crate) fn load_cl_bundle_into_cache(
    project: &ProjectDocument,
    ctx: &McpSessionContext,
    raw_path: &str,
    cad_revision: u64,
    cache: &mut ToolpathCache,
) -> Result<(), String> {
    let scoped = resolve_workspace_scoped_input_path(ctx, raw_path, "cl_bundle_path")?;
    let raw_text = std::fs::read_to_string(&scoped)
        .map_err(|e| format!("failed to read CL bundle '{}': {e}", scoped.display()))?;
    let bundle: ClBundleFile = serde_json::from_str(&raw_text)
        .map_err(|e| format!("failed to parse CL bundle JSON '{}': {e}", scoped.display()))?;
    for (s_idx, setup) in project.setups.iter().enumerate() {
        for (o_idx, op) in setup.operations.iter().enumerate() {
            let entry = bundle
                .operations
                .get(&op.id)
                .or_else(|| bundle.operations.get(&format!("{}/{}", setup.id, op.id)))
                .or_else(|| bundle.operations.values().find(|v| v.op_id == op.id));
            if let Some(entry) = entry
                && let Some(hash) =
                    compute_operation_input_hash(project, s_idx, o_idx, cad_revision)
            {
                cache.insert(op.id.clone(), hash, Arc::new(entry.toolpath.clone()));
            }
        }
    }
    Ok(())
}

pub(crate) fn write_stock_mesh_stl(
    sim: &SetupSimulationResult,
    smooth: bool,
    out_path: &Path,
) -> Result<usize, String> {
    let mesh = sim.extract_stock_mesh_with_options(
        &sim.final_stock,
        SimMeshOptions::new(SimStockColorMode::Metallic, smooth),
    );
    let mut tris = Vec::with_capacity(mesh.indices.len() / 3);
    for tri in mesh.indices.as_chunks::<3>().0 {
        let (Some(v0), Some(v1), Some(v2)) = (
            mesh.vertices.get(tri[0] as usize),
            mesh.vertices.get(tri[1] as usize),
            mesh.vertices.get(tri[2] as usize),
        ) else {
            continue;
        };
        tris.push([
            DVec3::new(
                f64::from(v0.pos_mm[0]),
                f64::from(v0.pos_mm[1]),
                f64::from(v0.pos_mm[2]),
            ),
            DVec3::new(
                f64::from(v1.pos_mm[0]),
                f64::from(v1.pos_mm[1]),
                f64::from(v1.pos_mm[2]),
            ),
            DVec3::new(
                f64::from(v2.pos_mm[0]),
                f64::from(v2.pos_mm[1]),
                f64::from(v2.pos_mm[2]),
            ),
        ]);
    }
    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create dir '{}': {e}", parent.display()))?;
    }
    let stl_bytes = encode_binary_stl("chipcutter_sim_stock", &tris);
    std::fs::write(out_path, stl_bytes)
        .map_err(|e| format!("failed to write STL '{}': {e}", out_path.display()))?;
    Ok(tris.len())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_setup_sim_json(
    metrics: &SimulationMetricsReport,
    smooth_preview: Option<&SmoothPreviewReport>,
    ray_probes: &[StockRayProbeReport],
    tab_verification: Option<&TabVerificationReport>,
    rotary_zone_metrics: Option<&RotaryUZonesReport>,
    exported_stl: Option<&str>,
    exported_stl_triangles: Option<usize>,
) -> Value {
    let tab_ok = tab_verification.is_none_or(|tv| tv.passed);
    let mut obj = serde_json::to_value(metrics).unwrap_or_else(|_| json!({}));
    if let Some(map) = obj.as_object_mut() {
        map.insert("passed".to_string(), json!(metrics.passed && tab_ok));
        map.insert("ray_probes".to_string(), json!(ray_probes));
        if let Some(sp) = smooth_preview {
            map.insert("smooth_preview".to_string(), json!(sp));
        }
        if let Some(tv) = tab_verification {
            map.insert("tab_verification".to_string(), json!(tv));
        }
        if let Some(rz) = rotary_zone_metrics {
            map.insert("rotary_zone_metrics".to_string(), json!(rz));
        }
        if let Some(stl) = exported_stl {
            map.insert("exported_stock_stl".to_string(), json!(stl));
        }
        if let Some(tris) = exported_stl_triangles {
            map.insert("exported_stock_stl_triangles".to_string(), json!(tris));
        }
    }
    obj
}
