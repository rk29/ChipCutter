//! Phase 52 (`p52-m5`) BDD steps for V-Carve arc integrity, dialect-aware `G91.1` headers,
//! and standalone G-code backplot arc-geometry fault diagnostics (`vcarve_arc_integrity.feature`).

use std::collections::BTreeMap;

use chip_cad::CadDocument;
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, Setup, StockConfig, StrategyParams,
    WorkOffsetSlot,
};
use chip_math::{Aabb2, DVec2, DisplayUnit, ParamLength};
use chip_post::{PostUnits, resolve_post_profile};
use chip_project::{BackplotStockSpec, ProjectDocument};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};
use chip_sketch::{
    SketchAnchor, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer, SketchPlaneRef,
    SketchTextSpec, SvgImportOptions, import_svg_bytes,
};
use chip_tools::default_starter_tool_library;

use crate::{
    driver::{
        DriverBackplotRequest, DriverPostRequest,
        mesh_features_vcarve_types::{
            verify_backplot_reports_arc_warning, verify_backplot_zero_arc_warnings,
            verify_posted_cutting_moves_within_bounds, verify_posted_header_g91_1,
            verify_zero_implicit_full_circle_arcs,
        },
    },
    registry::{StepError, StepRegistry},
    steps::params::{ArcPostDialect, ArcPostUnits, VcarveArcDiagnosticKind, VcarveArcFaultKind},
    template::StepArgs,
    world::BddWorld,
};

const CURVED_TEXT_SVG: &str = r##"
<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="32mm" viewBox="0 0 60 32">
  <path d="M 8,16 C 8,6 24,6 24,16 C 24,26 8,26 8,16 Z M 13,16 C 13,11 19,11 19,16 C 19,21 13,21 13,16 Z" fill="black"/>
  <path d="M 32,8 Q 44,3 52,11 C 56,16 50,25 41,26 Q 32,27 32,19 C 32,14 38,12 43,15 C 47,18 41,22 37,19 L 32,8 Z" fill="black"/>
</svg>
"##;

pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "a pure-2d setup with curved outline text artwork on rectangular-box stock",
        given_pure_2d_curved_text_setup,
    );
    reg.given_template(
        "a flat-depth v-carve operation with carve depth {depth:VarNum} mm and a v-bit cutter",
        given_flat_depth_vcarve_with_var_depth,
    );
    reg.given(
        "a flat-depth v-carve operation with a v-bit cutter",
        given_flat_depth_vcarve_default,
    );
    reg.given_template(
        "the active post-processor dialect is {dialect:ArcPostDialect} outputting {units:ArcPostUnits} units",
        given_active_post_dialect_and_units,
    );
    reg.when_param(
        "I post G-code for the {dialect:ArcPostDialect} dialect",
        when_post_gcode_for_dialect,
    );
    reg.then(
        "the posted G-code contains zero implicit full-circle arc moves",
        then_posted_gcode_zero_implicit_full_circles,
    );
    reg.then(
        "every posted cutting move stays within the curved artwork bounds plus cutter radius",
        then_posted_cutting_moves_within_artwork_bounds,
    );
    reg.then(
        "standalone backplot reports zero arc-geometry warnings",
        then_backplot_reports_zero_arc_warnings,
    );
    reg.then(
        "the posted G-code header includes an incremental arc-center mode code G91.1",
        then_posted_header_includes_g91_1,
    );
    reg.then(
        "the posted G-code header omits G91.1",
        then_posted_header_omits_g91_1,
    );

    // External G-code arc fault backplot audit
    reg.given_param(
        "an external G-code file on disk containing a {fault:VcarveArcFaultKind} arc move",
        given_external_gcode_with_arc_fault,
    );
    reg.when(
        "I run standalone G-code backplot verification on the external G-code file",
        when_run_backplot_on_external_gcode_file,
    );
    reg.then_param(
        "standalone backplot reports a {diagnostic:VcarveArcDiagnosticKind} arc warning",
        then_backplot_reports_arc_warning,
    );
}

fn build_curved_outline_text_sketch(setup_id: &str) -> Result<SketchLayer, StepError> {
    // Combine real curved TrueType glyph outlines ("O S") with cubic/quadratic SVG paths so
    // flat-depth V-Carving exercises biarc-fitted curves and true arcs across dialects & units.
    let mut svg_rep = import_svg_bytes(
        CURVED_TEXT_SVG.as_bytes(),
        &SvgImportOptions {
            sketch_id: "sk_p52_curved_text".to_string(),
            sketch_name: "Curved Outline Text".to_string(),
            setup_id: setup_id.to_string(),
            ..SvgImportOptions::default()
        },
    )
    .map_err(|e| StepError::Execution(format!("import curved SVG artwork: {e}")))?;

    svg_rep.sketch.entities.push(SketchEntityEntry {
        id: "ent_p52_ttf_os".to_string(),
        name: "Curved Text OS".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "OS".to_string(),
            font: SketchFontSource::BuiltinSansBold,
            cap_height: ParamLength::from_mm(18.0),
            x: ParamLength::from_mm(66.0),
            y: ParamLength::from_mm(8.0),
            ..SketchTextSpec::default()
        }),
    });
    svg_rep.sketch.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    svg_rep.sketch.rebuild_regions(None);
    if svg_rep.sketch.regions.is_empty() {
        return Err(StepError::Execution(
            "curved outline text sketch produced zero closed regions".to_string(),
        ));
    }
    Ok(svg_rep.sketch)
}

fn given_pure_2d_curved_text_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let starter = default_starter_tool_library();
    let mut project = ProjectDocument::new_pure_2d_sheet(
        "P52 V-Carve Arc Integrity",
        12.0,
        DisplayUnit::Millimeter,
        &starter.tools,
    );
    project.setups.clear();

    let mut setup = Setup::new("setup_p52_vc", "V-Carve Pure 2D", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(10.0),
        side_neg_x: ParamLength::from_mm(10.0),
        side_pos_y: ParamLength::from_mm(10.0),
        side_neg_y: ParamLength::from_mm(10.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };

    let sketch = build_curved_outline_text_sketch(&setup.id)?;
    let sketch_id = sketch.id.clone();
    let empty_cad = CadDocument::empty();

    project.sketches.push(sketch);
    project.setups.push(setup);

    let qctx = chip_project::QueryContext::empty().with_primary_cad(&empty_cad);
    let readout = chip_project::ProjectSession::new(project.clone())
        .extract_setup_sketch_regions(0, &sketch_id, &qctx)
        .map_err(|e| StepError::Execution(format!("extract pure-2d vcarve sketch regions: {e}")))?;
    let art_box = readout
        .regions_bounds_wcs_xy_mm
        .map(|(lo, hi)| Aabb2 {
            min: DVec2::new(lo[0], lo[1]),
            max: DVec2::new(hi[0], hi[1]),
        })
        .unwrap_or(Aabb2::EMPTY);

    world.install_project(project);
    world.cad_doc = Some(empty_cad);
    world.primary_model_bytes = None;
    world.model_files.clear();
    world.toolpath_cache.clear();
    world.posted_files.clear();
    world.set_active_setup(0);
    world.mesh_features_vcarve.custom_post_profile = None;
    world.mesh_features_vcarve.vcarve_artwork_bounds_wcs = Some(art_box);
    world.record_observation(
        "vcarve_artwork_bounds_wcs",
        format!(
            "X=[{:.2}..{:.2}] Y=[{:.2}..{:.2}]",
            art_box.min.x, art_box.max.x, art_box.min.y, art_box.max.y
        ),
    );
    Ok(())
}

fn append_flat_depth_vcarve_op(world: &mut BddWorld, flat_depth_mm: f64) -> Result<(), StepError> {
    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let vbit = project
        .tools
        .iter()
        .find(|t| {
            matches!(
                t.geometry,
                chip_tools::CutterGeometry::ChamferMill {
                    included_angle_deg,
                    ..
                } if (included_angle_deg - 60.0).abs() < 5.0
            )
        })
        .cloned()
        .ok_or_else(|| StepError::MissingState("60-degree V-bit cutter in project".to_string()))?;
    let cutter_r = 0.5 * vbit.geometry.cutting_diameter_mm();

    let sketch = project
        .sketches
        .first()
        .ok_or_else(|| StepError::MissingState("curved text sketch".to_string()))?;
    let selections: Vec<GeometrySelectionItem> = sketch
        .regions
        .iter()
        .map(|reg| GeometrySelectionItem::SketchRegion {
            sketch_id: sketch.id.clone(),
            region_id: reg.id.clone(),
        })
        .collect();

    let mut op = Operation::new("op_p52_vcarve", "Flat-Depth V-Carve", OperationKind::VCarve);
    op.tool_id = Some(vbit.id.clone());
    op.preset_id = vbit.presets.first().map(|p| p.id.clone());
    op.selections = selections;
    if let StrategyParams::VCarve(vp) = op.strategy_mut() {
        vp.flat_depth = Some(ParamLength::from_mm(flat_depth_mm));
    }

    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations.push(op);

    drop(project);
    world.mesh_features_vcarve.vcarve_cutter_radius_mm = Some(cutter_r);
    world.record_observation("vcarve_flat_depth_mm", format!("{flat_depth_mm:.3}"));
    world.record_observation("vcarve_cutter_radius_mm", format!("{cutter_r:.3}"));
    Ok(())
}

fn given_flat_depth_vcarve_with_var_depth(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let depth = args.var_num("depth")?;
    append_flat_depth_vcarve_op(world, depth)
}

fn given_flat_depth_vcarve_default(world: &mut BddWorld) -> Result<(), StepError> {
    append_flat_depth_vcarve_op(world, 2.0)
}

fn given_active_post_dialect_and_units(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let dialect: ArcPostDialect = args.param("dialect")?;
    let units: ArcPostUnits = args.param("units")?;
    let base_id = dialect.profile_id();

    let mut profile = resolve_post_profile(base_id, None)
        .map_err(|e| StepError::Execution(format!("resolve post profile '{base_id}': {e}")))?;

    let active_setup_idx = world.active_setup_idx;
    let mut project = world.edit_project_doc()?;
    let setup = project
        .setups
        .get_mut(active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.post_profile = base_id.to_string();

    match units {
        ArcPostUnits::Metric => {
            drop(project);
            world.mesh_features_vcarve.custom_post_profile = None;
        }
        ArcPostUnits::Inch => {
            profile.id = format!("{base_id}_p52_inch");
            profile.units = PostUnits::Inch;
            profile.is_builtin = false;
            drop(project);
            world.mesh_features_vcarve.custom_post_profile = Some(profile);
        }
    }
    world.record_observation("post_dialect", base_id);
    world.record_observation("post_units", format!("{units:?}"));
    Ok(())
}

fn when_post_gcode_for_dialect(
    world: &mut BddWorld,
    dialect: ArcPostDialect,
) -> Result<(), StepError> {
    let profile_id = dialect.profile_id();
    let profile = resolve_post_profile(profile_id, None)
        .map_err(|e| StepError::Execution(format!("resolve post profile '{profile_id}': {e}")))?;
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project: &project,
            setup_idx: world.active_setup_idx,
            cad_doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: model_ref,
            extra_model_files: (!world.model_files.is_empty()).then_some(&world.model_files),
            post_profile: &profile,
            program_stem: "p52_dialect_check",
        })?
        .map_err(|e| StepError::Execution(format!("post_project_setup '{profile_id}': {e}")))?;
    world.mark_driver_exercised();
    world.posted_files = files;
    world.record_observation("posted_dialect", profile_id);
    Ok(())
}

fn then_posted_gcode_zero_implicit_full_circles(world: &mut BddWorld) -> Result<(), StepError> {
    verify_zero_implicit_full_circle_arcs(&world.posted_files)
}

fn then_posted_cutting_moves_within_artwork_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let bounds = world
        .mesh_features_vcarve
        .vcarve_artwork_bounds_wcs
        .ok_or_else(|| StepError::MissingState("vcarve_artwork_bounds_wcs".to_string()))?;
    let cutter_r = world
        .mesh_features_vcarve
        .vcarve_cutter_radius_mm
        .ok_or_else(|| StepError::MissingState("vcarve_cutter_radius_mm".to_string()))?;
    verify_posted_cutting_moves_within_bounds(&world.posted_files, bounds, cutter_r)
}

fn then_backplot_reports_zero_arc_warnings(world: &mut BddWorld) -> Result<(), StepError> {
    let obs = world
        .mesh_features_vcarve
        .external_backplot_obs
        .as_ref()
        .or(world.cross_surface_parity.posted_backplot_obs.as_ref())
        .ok_or_else(|| StepError::MissingState("standalone backplot observation".to_string()))?;
    verify_backplot_zero_arc_warnings(obs)
}

fn then_posted_header_includes_g91_1(world: &mut BddWorld) -> Result<(), StepError> {
    verify_posted_header_g91_1(&world.posted_files, true)
}

fn then_posted_header_omits_g91_1(world: &mut BddWorld) -> Result<(), StepError> {
    verify_posted_header_g91_1(&world.posted_files, false)
}

fn given_external_gcode_with_arc_fault(
    world: &mut BddWorld,
    fault: VcarveArcFaultKind,
) -> Result<(), StepError> {
    let (file_name, gcode) = match fault {
        VcarveArcFaultKind::EndpointRadiusMismatch => (
            "p52_radius_mismatch.nc",
            "(TOOL: T1 Flat Endmill D=6.000mm)\n\
             (STOCK: BOX 40.000 x 40.000 x 10.000 mm)\n\
             G90 G21 G17 G91.1 G54\n\
             T1 M6\n\
             S12000 M3\n\
             G0 Z10.000\n\
             G0 X10.000 Y0.000\n\
             G1 Z-1.000 F300\n\
             G3 X0.000 Y10.015 I-10.000 J0.000 F600\n\
             G0 Z10.000\n\
             M5\n\
             M30\n",
        ),
        VcarveArcFaultKind::ExcessiveRadiusSweep => (
            "p52_excessive_radius.nc",
            "(TOOL: T1 Flat Endmill D=6.000mm)\n\
             (STOCK: BOX 40.000 x 40.000 x 10.000 mm)\n\
             G90 G21 G17 G91.1 G54\n\
             T1 M6\n\
             S12000 M3\n\
             G0 Z10.000\n\
             G0 X20.000 Y20.000\n\
             G1 Z-1.000 F300\n\
             G3 X20.000 Y20.002 I-5000.000 J0.000 F600\n\
             G0 Z10.000\n\
             M5\n\
             M30\n",
        ),
        VcarveArcFaultKind::CollapsedEndpointArc => (
            "p52_collapsed_arc.nc",
            "(TOOL: T1 Flat Endmill D=6.000mm)\n\
             (STOCK: BOX 40.000 x 40.000 x 10.000 mm)\n\
             G90 G21 G17 G91.1 G54\n\
             T1 M6\n\
             S12000 M3\n\
             G0 Z10.000\n\
             G0 X15.000 Y15.000\n\
             G1 Z-1.000 F300\n\
             G3 X15.000 Y15.000 I-3.500 J3.500 F600\n\
             G0 Z10.000\n\
             M5\n\
             M30\n",
        ),
    };
    world.mesh_features_vcarve.external_gcode_file =
        Some((file_name.to_string(), gcode.to_string()));
    world.mesh_features_vcarve.external_backplot_obs = None;
    world.record_observation("external_arc_fault", format!("{fault:?}"));
    Ok(())
}

fn when_run_backplot_on_external_gcode_file(world: &mut BddWorld) -> Result<(), StepError> {
    let (file_name, gcode_text) = world
        .mesh_features_vcarve
        .external_gcode_file
        .clone()
        .ok_or_else(|| StepError::MissingState("external_gcode_file".to_string()))?;
    let empty_overrides = BTreeMap::new();
    let obs = world
        .driver
        .run_standalone_backplot(&DriverBackplotRequest {
            label: &file_name,
            gcode_text: &gcode_text,
            tool_overrides: &empty_overrides,
            cli_tool_specs: &[],
            tool_library: None,
            stock: BackplotStockSpec::default(),
            machine_id: None,
            target_stl_bytes: None,
            engine: SimEngineKind::Heightmap,
            backend_choice: SimComputeBackendChoice::Cpu,
            resolution: SimResolution::Standard,
        })?;
    world.mark_driver_exercised();
    world.record_observation(
        "external_backplot_parse_diags",
        format!("{}", obs.parse_diagnostics.len()),
    );
    world.mesh_features_vcarve.external_backplot_obs = Some(obs);
    Ok(())
}

fn then_backplot_reports_arc_warning(
    world: &mut BddWorld,
    diagnostic: VcarveArcDiagnosticKind,
) -> Result<(), StepError> {
    let obs = world
        .mesh_features_vcarve
        .external_backplot_obs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("external_backplot_obs".to_string()))?;
    verify_backplot_reports_arc_warning(obs, diagnostic)
}
