//! `chipcutter sketch` — 2D Sketch Layer creation, primitive/text authoring, region rebuild,
//! inspection, and Setup-aligned feature extraction (`list`, `inspect`, `create`, `add-rect`,
//! `add-circle`, `add-slot`, `add-polygon`, `add-polyline`, `add-bolt-circle`, `add-text`,
//! `move-entity`, `set-construction`, `remove-entity`, `rebuild`, `extract-features`,
//! `transform`, `import-2d`).

mod args;
mod author;
mod import;
mod inspect;
mod manage;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use chip_cad::CadDocument;
use chip_math::EvalContext;
use chip_project::{ProjectDocument, QueryContext, resolve_model_path};
use chip_sketch::{CustomFontMap, SketchLayer};
use serde::Serialize;

use crate::{
    commands::{load_project_part_cads, load_setup_cad_doc},
    io::CliExitCode,
};

pub use args::*;
pub use author::*;
pub use import::*;
pub use inspect::*;
pub use manage::*;

#[derive(Serialize)]
pub(super) struct EntityMutationJson {
    pub(super) sketch_id: String,
    pub(super) entity_id: String,
    pub(super) entity_name: String,
    pub(super) entity_count: usize,
    pub(super) region_count: usize,
    pub(super) output_path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) invalidated_setup_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) invalidated_op_ids: Vec<String>,
}

pub(super) struct CliSketchContext {
    pub(super) custom_fonts: CustomFontMap,
    pub(super) part_cads: BTreeMap<String, CadDocument>,
    pub(super) project_dir: Option<PathBuf>,
}

impl CliSketchContext {
    pub(super) fn load(doc: &ProjectDocument, project_dir: Option<&Path>) -> Self {
        let custom_fonts = doc.load_custom_fonts(project_dir);
        let part_cads = load_project_part_cads(doc, project_dir).unwrap_or_default();
        Self {
            custom_fonts,
            part_cads,
            project_dir: project_dir.map(Path::to_path_buf),
        }
    }

    pub(super) fn preload_custom_font(&mut self, path: &str, sha256: &str) {
        if self.custom_fonts.contains_key(path) {
            return;
        }
        let disk_path = if Path::new(path).exists() {
            PathBuf::from(path)
        } else {
            resolve_model_path(self.project_dir.as_deref(), path)
        };
        if let Ok(bytes) = std::fs::read(&disk_path) {
            let arc_buf = Arc::new(bytes);
            self.custom_fonts
                .insert(path.to_string(), Arc::clone(&arc_buf));
            if !sha256.is_empty() {
                self.custom_fonts.insert(sha256.to_string(), arc_buf);
            }
        }
    }

    pub(super) fn as_query_context(&self) -> QueryContext<'_> {
        let mut ctx = QueryContext::empty().with_custom_fonts(&self.custom_fonts);
        if !self.part_cads.is_empty() {
            ctx = ctx.with_cad_docs(&self.part_cads);
        }
        if let Some(dir) = self.project_dir.as_deref() {
            ctx = ctx.with_project_dir(dir);
        }
        ctx
    }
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

#[inline(never)]
pub fn dispatch_sketch(cmd: SketchCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        SketchCommands::List(args) => run_sketch_list(*args),
        SketchCommands::Inspect(args) => run_sketch_inspect(*args),
        SketchCommands::Create(args) => run_sketch_create(*args),
        SketchCommands::Edit(args) => run_sketch_edit(*args),
        SketchCommands::Duplicate(args) => run_sketch_duplicate(*args),
        SketchCommands::Remove(args) => run_sketch_remove(*args),
        SketchCommands::Reorder(args) => run_sketch_reorder(*args),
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
        SketchCommands::DuplicateEntity(args) => run_sketch_duplicate_entity(*args),
        SketchCommands::Rebuild(args) => run_sketch_rebuild(*args),
        SketchCommands::ExtractFeatures(args) => run_sketch_extract_features(*args),
        SketchCommands::Transform(args) => run_sketch_transform(*args),
        SketchCommands::Import2d(args) => run_sketch_import_2d(*args),
    }
}
