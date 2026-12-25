//! `chipcutter sketch` — 2D Sketch Layer creation, primitive/text authoring, region rebuild,
//! inspection, and Setup-aligned feature extraction (`list`, `inspect`, `create`, `add-rect`,
//! `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `add-bolt-circle`, `add-text`,
//! `move-entity`, `set-construction`, `remove-entity`, `rebuild`, `extract-features`,
//! `transform`, `import-2d`).

mod args;
mod author;
mod import;
mod inspect;

use std::path::{Path, PathBuf};

use chip_math::EvalContext;
use chip_project::{ProjectDocument, mark_sketch_dependent_ops_dirty};
use chip_sketch::SketchLayer;
use serde::Serialize;

use crate::{
    commands::{author_util::save_project_to_dest, load_setup_cad_doc},
    io::CliExitCode,
};

pub use args::*;
pub use author::*;
pub use import::*;
pub use inspect::*;

#[derive(Serialize)]
pub(super) struct EntityMutationJson {
    pub(super) sketch_id: String,
    pub(super) entity_id: String,
    pub(super) entity_name: String,
    pub(super) entity_count: usize,
    pub(super) region_count: usize,
    pub(super) output_path: String,
}

pub(super) fn find_entity_index(sk: &SketchLayer, filter: &str) -> Result<usize, String> {
    let raw = filter.trim();
    if let Some(i) = sk
        .entities
        .iter()
        .position(|e| e.id.eq_ignore_ascii_case(raw))
    {
        return Ok(i);
    }
    if let Some(i) = sk
        .entities
        .iter()
        .position(|e| e.name.eq_ignore_ascii_case(raw))
    {
        return Ok(i);
    }
    if let Ok(i) = raw.parse::<usize>()
        && i < sk.entities.len()
    {
        return Ok(i);
    }
    Err(format!("entity '{raw}' not found in sketch '{}'", sk.id))
}

pub(super) fn allocate_entity_id(
    sk: &SketchLayer,
    explicit: Option<String>,
    prefix: &str,
) -> Result<String, String> {
    if let Some(id) = explicit {
        if id.trim().is_empty() {
            return Err("--id must not be empty".to_string());
        }
        if sk.entities.iter().any(|e| e.id == id) {
            return Err(format!(
                "entity ID '{id}' already exists in sketch '{}'",
                sk.id
            ));
        }
        return Ok(id);
    }
    let mut n = sk.entities.len() + 1;
    loop {
        let cand = format!("{prefix}_{n}");
        if !sk.entities.iter().any(|e| e.id == cand) {
            return Ok(cand);
        }
        n += 1;
    }
}

pub(super) fn sketch_eval_context(
    proj: &ProjectDocument,
    sketch_idx: usize,
    project_dir: Option<&Path>,
) -> EvalContext {
    let target_setup = proj.sketches[sketch_idx].anchor.setup_id();
    let setup_idx = proj
        .setups
        .iter()
        .position(|s| s.id == target_setup)
        .unwrap_or(0);
    if let Ok(cad_doc) = load_setup_cad_doc(proj, setup_idx, project_dir)
        && let Some(setup) = proj.setups.get(setup_idx)
        && let Ok(resolved) =
            setup.resolve_with_sketches(&cad_doc, &proj.sketches, proj.display_units)
    {
        return resolved.eval_context(proj.display_units);
    }
    EvalContext::new(proj.display_units)
}

pub(super) fn finalize_sketch_mutation(
    proj: &mut ProjectDocument,
    sketch_idx: usize,
    source_path: &Path,
    output: Option<PathBuf>,
) -> Result<(PathBuf, usize, usize), Box<dyn std::error::Error>> {
    let ctx = sketch_eval_context(proj, sketch_idx, source_path.parent());
    let custom_fonts = proj.load_custom_fonts(source_path.parent());
    let sk_id = proj.sketches[sketch_idx].id.clone();
    proj.sketches[sketch_idx].reevaluate(&ctx);
    proj.sketches[sketch_idx].rebuild_regions(Some(&custom_fonts));
    let ent_count = proj.sketches[sketch_idx].entities.len();
    let reg_count = proj.sketches[sketch_idx].regions.len();
    mark_sketch_dependent_ops_dirty(proj, &sk_id);
    let dest = save_project_to_dest(proj, source_path, output)?;
    Ok((dest, ent_count, reg_count))
}

#[inline(never)]
pub fn dispatch_sketch(cmd: SketchCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        SketchCommands::List(args) => run_sketch_list(*args),
        SketchCommands::Inspect(args) => run_sketch_inspect(*args),
        SketchCommands::Create(args) => run_sketch_create(*args),
        SketchCommands::AddRect(args) => run_sketch_add_rect(*args),
        SketchCommands::AddCircle(args) => run_sketch_add_circle(*args),
        SketchCommands::AddSlot(args) => run_sketch_add_slot(*args),
        SketchCommands::AddPolygon(args) => run_sketch_add_polygon(*args),
        SketchCommands::AddPolyline(args) => run_sketch_add_polyline(*args),
        SketchCommands::AddBoltCircle(args) => run_sketch_add_bolt_circle(*args),
        SketchCommands::AddText(args) => run_sketch_add_text(*args),
        SketchCommands::MoveEntity(args) => run_sketch_move_entity(*args),
        SketchCommands::SetConstruction(args) => run_sketch_set_construction(*args),
        SketchCommands::RemoveEntity(args) => run_sketch_remove_entity(*args),
        SketchCommands::Rebuild(args) => run_sketch_rebuild(*args),
        SketchCommands::ExtractFeatures(args) => run_sketch_extract_features(*args),
        SketchCommands::Transform(args) => run_sketch_transform(*args),
        SketchCommands::Import2d(args) => run_sketch_import_2d(*args),
    }
}
