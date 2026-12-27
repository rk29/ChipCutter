use std::path::PathBuf;

use crate::{commands::load_project_part_cads, io::CliExitCode};

use chip_math::DisplayUnit;
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    portable_model_path,
};
use chip_sketch::{
    DxfImportOptions, SketchLayer, SvgImportOptions, VectorImportUnits, import_dxf_path,
    import_svg_path,
};
use chip_tools::default_starter_tool_library;
use clap::Args;

#[derive(Debug, Args)]
pub struct Import2dArgs {
    /// Input `.dxf` or `.svg` vector file.
    pub input: PathBuf,
    /// Destination `.chip.toml` project file.
    #[arg(short, long)]
    pub output: PathBuf,
    /// Optional existing `.chip.toml` project to append the `SketchLayer` onto.
    #[arg(long = "project")]
    pub existing_project: Option<PathBuf>,
    /// Vector unit override (`auto`, `auto_in`, `mm`, `in`, `cm`).
    #[arg(long, default_value = "auto")]
    pub units: String,
    /// SVG unitless pixel DPI (`96` CSS/Inkscape, `72` Illustrator, `90` legacy Inkscape).
    #[arg(long, default_value_t = 96.0)]
    pub svg_dpi: f64,
    /// Endpoint gap-healing join tolerance in millimeters (`0.05` default).
    #[arg(long, default_value_t = 0.05)]
    pub join_tol: f64,
    /// Sheet Z thickness (`mm`) when initializing a new Pure-2D project.
    #[arg(long = "thickness", default_value_t = 6.0)]
    pub sheet_thickness_mm: f64,
}

#[inline(never)]
pub fn run_import_2d(args: Import2dArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let ext = args
        .input
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let doc = match &args.existing_project {
        Some(existing) => ProjectDocument::load_from_path(existing)?,
        None => {
            let stem = args
                .input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Pure 2D Job");
            let starter = default_starter_tool_library();
            ProjectDocument::new_pure_2d_sheet(
                stem,
                args.sheet_thickness_mm,
                DisplayUnit::Millimeter,
                &starter.tools,
            )
        }
    };

    let setup_id = doc
        .setups
        .first()
        .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
    let rel_vec = portable_model_path(Some(&args.output), &args.input);
    let v_units = VectorImportUnits::parse(&args.units)?;

    let sketch: SketchLayer = match ext.as_str() {
        "dxf" => {
            let rep = import_dxf_path(
                &args.input,
                DxfImportOptions {
                    sketch_id: String::new(),
                    setup_id,
                    source_path: Some(rel_vec),
                    units: v_units,
                    join_tolerance_mm: args.join_tol,
                    ..DxfImportOptions::default()
                },
            )?;
            rep.sketch
        }
        "svg" => {
            let rep = import_svg_path(
                &args.input,
                SvgImportOptions {
                    sketch_id: String::new(),
                    setup_id,
                    source_path: Some(rel_vec),
                    svg_dpi: args.svg_dpi,
                    units_override: v_units.explicit_override(),
                    join_tolerance_mm: args.join_tol,
                    ..SvgImportOptions::default()
                },
            )?;
            rep.sketch
        }
        _ => {
            return Err(format!(
                "unsupported 2D vector file extension '{}' (expected .dxf or .svg)",
                args.input.display()
            )
            .into());
        }
    };

    let project_dir = args
        .existing_project
        .as_deref()
        .and_then(std::path::Path::parent)
        .or_else(|| args.output.parent());
    let custom_fonts = doc.load_custom_fonts(project_dir);
    let part_cads = load_project_part_cads(&doc, project_dir).unwrap_or_default();
    let mut qctx = QueryContext::empty().with_custom_fonts(&custom_fonts);
    if !part_cads.is_empty() {
        qctx = qctx.with_cad_docs(&part_cads);
    }
    if let Some(dir) = project_dir {
        qctx = qctx.with_project_dir(dir);
    }

    let mut session = ProjectSession::new(doc);
    let sketch_idx = match session.execute_with_context(
        ProjectCommand::AddSketch {
            sketch: Box::new(sketch),
            initial_transform: None,
            undo_label: None,
        },
        &qctx,
    )? {
        CommandOutcome::SketchAdded { sketch_idx, .. } => sketch_idx,
        _ => return Err("unexpected command outcome for AddSketch".into()),
    };

    let added = &session.doc().sketches[sketch_idx];
    crate::cli_println!(
        "Imported '{}' -> Sketch '{}' ({} entities, {} planar regions, {} circle(s), {} open chain(s)).",
        args.input.display(),
        added.name,
        added.entities.len(),
        added.regions.len(),
        added.circle_count(),
        added.open_chain_count()
    );
    session.doc().save_to_path(&args.output)?;
    crate::cli_println!("Saved project to {}", args.output.display());
    Ok(CliExitCode::SUCCESS)
}
