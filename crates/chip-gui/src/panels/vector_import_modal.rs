use std::{collections::HashSet, path::PathBuf};

use chip_fixtures::{sample_badge_logo_svg, sample_router_panel_dxf};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, QueryContext,
    portable_model_path,
};
use chip_sketch::{
    DxfImportOptions, DxfImportReport, SketchAnchor, SketchDiagnosticKind, SketchLayer,
    SketchPlaneRef, SketchTransform2D, SketchTransformAnchor, SvgImportOptions, SvgImportReport,
    VectorAssetFormat, VectorImportUnits, import_dxf_bytes, import_svg_bytes,
};
use chip_tools::ToolLibrary;

use crate::widgets::{
    BannerKind, INPUT_COL_WIDTH, ModalShell, drag_length_mm, grid_row, inline_banner,
    inspector_grid, modal_footer, primary_button, static_card,
};

/// Modal dialog state for importing `.dxf` and `.svg` 2D vector files with live scale,
/// unit/DPI overrides, layer filtering, and gap-healing diagnostics (`11-sketches-vectors.md`).
pub struct VectorImportModalState {
    pub open: bool,
    source_path: Option<PathBuf>,
    source_label: String,
    raw_bytes: Vec<u8>,
    format: VectorAssetFormat,

    sketch_name: String,
    plane_ref: SketchPlaneRef,
    z_offset_mm: f64,
    units_choice: UnitsChoice,
    svg_dpi: f64,
    join_tolerance_mm: f64,
    arc_fit_tolerance_mm: f64,
    sheet_thickness_mm: f64,

    available_layers: Vec<String>,
    enabled_layers: HashSet<String>,

    pub uniform_scale: f64,
    pub fit_width_mm: Option<f64>,
    pub fit_height_mm: Option<f64>,
    pub center_at_origin: bool,
    pub rotation_deg: f64,

    preview_sketch: Option<SketchLayer>,
    preview_scale_info: String,
    preview_error: Option<String>,
    dirty_preview: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnitsChoice {
    AutoMm,
    AutoInch,
    ForceMm,
    ForceInch,
    ForceCm,
}

impl UnitsChoice {
    const ALL: [Self; 5] = [
        Self::AutoMm,
        Self::AutoInch,
        Self::ForceMm,
        Self::ForceInch,
        Self::ForceCm,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::AutoMm => "Auto-Detect (Fallback: mm)",
            Self::AutoInch => "Auto-Detect (Fallback: in)",
            Self::ForceMm => "Force Millimeters (mm)",
            Self::ForceInch => "Force Inches (in)",
            Self::ForceCm => "Force Centimeters (cm)",
        }
    }

    const fn to_policy(self) -> VectorImportUnits {
        match self {
            Self::AutoMm => VectorImportUnits::AutoDetect {
                fallback: DisplayUnit::Millimeter,
            },
            Self::AutoInch => VectorImportUnits::AutoDetect {
                fallback: DisplayUnit::Inch,
            },
            Self::ForceMm => VectorImportUnits::Millimeters,
            Self::ForceInch => VectorImportUnits::Inches,
            Self::ForceCm => VectorImportUnits::Centimeters,
        }
    }
}

/// Outcome returned when the user commits an import in [`VectorImportModalState::show`].
pub enum VectorModalAction {
    AppendedSketch { sketch_name: String },
    CreatedPure2dJob { project_name: String },
}

/// Mutable app references passed into [`VectorImportModalState::show`].
pub struct VectorModalCtx<'a> {
    pub doc_session: &'a mut ProjectSession,
    pub project_file_path: Option<&'a std::path::Path>,
    pub active_setup_idx: usize,
    pub global_tools: &'a ToolLibrary,
    pub logs: &'a mut Vec<String>,
}

impl Default for VectorImportModalState {
    fn default() -> Self {
        let mut s = Self {
            open: false,
            source_path: None,
            source_label: "sample_router_panel.dxf (Built-In Fixture)".to_string(),
            raw_bytes: sample_router_panel_dxf(),
            format: VectorAssetFormat::Dxf,
            sketch_name: "Router Front Panel".to_string(),
            plane_ref: SketchPlaneRef::StockTop,
            z_offset_mm: 0.0,
            units_choice: UnitsChoice::AutoMm,
            svg_dpi: 96.0,
            join_tolerance_mm: 0.05,
            arc_fit_tolerance_mm: 0.01,
            sheet_thickness_mm: 6.0,
            available_layers: Vec::new(),
            enabled_layers: HashSet::new(),
            uniform_scale: 1.0,
            fit_width_mm: None,
            fit_height_mm: None,
            center_at_origin: false,
            rotation_deg: 0.0,
            preview_sketch: None,
            preview_scale_info: String::new(),
            preview_error: None,
            dirty_preview: true,
        };
        s.refresh_available_layers_from_raw();
        s
    }
}

impl VectorImportModalState {
    pub fn open_with_file_picker(&mut self) {
        self.open = true;
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "2D Vector Drawings (.dxf, .svg)",
                &["dxf", "DXF", "svg", "SVG"],
            )
            .pick_file()
        {
            self.load_from_disk_path(path);
        } else if self.preview_sketch.is_none() {
            self.dirty_preview = true;
        }
    }

    pub fn load_from_disk_path(&mut self, path: PathBuf) {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match std::fs::read(&path) {
            Ok(bytes) => {
                self.format = if ext == "svg" {
                    VectorAssetFormat::Svg
                } else {
                    VectorAssetFormat::Dxf
                };
                self.sketch_name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Imported Sketch")
                    .to_string();
                self.source_label = path.display().to_string();
                self.source_path = Some(path);
                self.raw_bytes = bytes;
                self.preview_error = None;
                self.refresh_available_layers_from_raw();
                self.dirty_preview = true;
            }
            Err(e) => {
                self.preview_error = Some(format!("Failed to read '{}': {e}", path.display()));
                self.preview_sketch = None;
            }
        }
    }

    fn load_sample_dxf(&mut self) {
        self.source_path = None;
        self.source_label = "sample_router_panel.dxf (Built-In Fixture)".to_string();
        self.raw_bytes = sample_router_panel_dxf();
        self.format = VectorAssetFormat::Dxf;
        self.sketch_name = "Router Front Panel".to_string();
        self.refresh_available_layers_from_raw();
        self.dirty_preview = true;
    }

    fn load_sample_svg(&mut self) {
        self.source_path = None;
        self.source_label = "sample_badge_logo.svg (Built-In Fixture)".to_string();
        self.raw_bytes = sample_badge_logo_svg().into_bytes();
        self.format = VectorAssetFormat::Svg;
        self.sketch_name = "Badge Emblem Logo".to_string();
        self.refresh_available_layers_from_raw();
        self.dirty_preview = true;
    }

    fn refresh_available_layers_from_raw(&mut self) {
        self.available_layers.clear();
        self.enabled_layers.clear();
        if self.format == VectorAssetFormat::Dxf
            && let Ok(rep) = import_dxf_bytes(&self.raw_bytes, &DxfImportOptions::default())
        {
            self.available_layers = rep.available_layers;
            self.enabled_layers = self.available_layers.iter().cloned().collect();
        }
    }

    /// Marks the preview sketch as needing recomputation on the next frame.
    pub fn mark_preview_dirty(&mut self) {
        self.dirty_preview = true;
    }

    /// Recomputes the preview sketch immediately for `setup_id`.
    pub fn recompute_preview_for_setup(&mut self, setup_id: &str, stored_path: Option<String>) {
        self.recompute_preview(setup_id, stored_path);
    }

    /// Returns the live post-transform preview group bounding box `(width_mm, height_mm)`, if valid.
    pub fn preview_bounding_box_mm(&self) -> Option<(f64, f64)> {
        let sk = self.preview_sketch.as_ref()?;
        let aabb = sk.bounding_box_2d().unwrap_or_else(|| sk.exact_aabb());
        let sz = aabb.size();
        Some((sz.x, sz.y))
    }

    /// Returns the current inline validation or import error message, if any.
    pub fn preview_error(&self) -> Option<&str> {
        self.preview_error.as_deref()
    }

    /// Returns a reference to the current transformed preview sketch, if valid.
    pub fn preview_sketch(&self) -> Option<&SketchLayer> {
        self.preview_sketch.as_ref()
    }

    /// Resets import-time group scale, fit, rotation, and centering back to identity.
    pub fn reset_group_transform(&mut self) {
        self.uniform_scale = 1.0;
        self.fit_width_mm = None;
        self.fit_height_mm = None;
        self.center_at_origin = false;
        self.rotation_deg = 0.0;
        self.dirty_preview = true;
    }

    fn build_group_transform(&self) -> SketchTransform2D {
        let base = if let Some(w) = self.fit_width_mm {
            let mut xf = SketchTransform2D::fit_width(w);
            xf.fit_height_mm = self.fit_height_mm;
            xf
        } else if let Some(h) = self.fit_height_mm {
            SketchTransform2D::fit_height(h)
        } else {
            SketchTransform2D::uniform_scale(self.uniform_scale)
        };
        base.with_rotation_deg(self.rotation_deg)
            .with_center_at_origin(self.center_at_origin)
            .with_anchor(SketchTransformAnchor::GroupCenter)
    }

    fn has_active_group_transform(&self) -> bool {
        (self.uniform_scale - 1.0).abs() > 1e-9
            || !self.uniform_scale.is_finite()
            || self.fit_width_mm.is_some()
            || self.fit_height_mm.is_some()
            || self.center_at_origin
            || self.rotation_deg.abs() > 1e-9
            || !self.rotation_deg.is_finite()
    }

    fn apply_group_transform_to_sketch(
        &self,
        sketch: &mut SketchLayer,
        base_scale_desc: String,
    ) -> Result<String, String> {
        if !self.has_active_group_transform() {
            return Ok(base_scale_desc);
        }
        let xform = self.build_group_transform();
        let post_bbox = sketch
            .transform_entities(&xform, None)
            .map_err(|e| e.to_string())?;
        let sz = post_bbox.size();
        Ok(format!(
            "{base_scale_desc} | Group: {:.2} x {:.2} mm",
            sz.x, sz.y
        ))
    }

    fn recompute_preview(&mut self, setup_id: &str, stored_path: Option<String>) {
        self.dirty_preview = false;
        self.preview_error = None;

        match self.format {
            VectorAssetFormat::Dxf => {
                let include_layers = if !self.available_layers.is_empty()
                    && self.enabled_layers.len() < self.available_layers.len()
                {
                    Some(self.enabled_layers.clone())
                } else {
                    None
                };
                let opts = DxfImportOptions {
                    sketch_id: "sketch_preview".to_string(),
                    sketch_name: self.sketch_name.clone(),
                    setup_id: setup_id.to_string(),
                    source_path: stored_path,
                    units: self.units_choice.to_policy(),
                    join_tolerance_mm: self.join_tolerance_mm,
                    arc_fit_tolerance_mm: self.arc_fit_tolerance_mm,
                    include_layers,
                };
                match import_dxf_bytes(&self.raw_bytes, &opts) {
                    Ok(mut rep) => {
                        rep.sketch.anchor = SketchAnchor::SetupXy {
                            setup_id: setup_id.to_string(),
                            plane_ref: self.plane_ref,
                            z_offset: ParamLength::from_mm(self.z_offset_mm),
                        };
                        match self.apply_group_transform_to_sketch(
                            &mut rep.sketch,
                            rep.detected_dxf_units,
                        ) {
                            Ok(info) => {
                                self.preview_scale_info = info;
                                self.preview_sketch = Some(rep.sketch);
                            }
                            Err(err) => {
                                self.preview_sketch = None;
                                self.preview_error = Some(err);
                            }
                        }
                    }
                    Err(e) => {
                        self.preview_sketch = None;
                        self.preview_error = Some(e.to_string());
                    }
                }
            }
            VectorAssetFormat::Svg => {
                let units_override = match self.units_choice {
                    UnitsChoice::ForceMm | UnitsChoice::ForceInch | UnitsChoice::ForceCm => {
                        Some(self.units_choice.to_policy())
                    }
                    UnitsChoice::AutoMm | UnitsChoice::AutoInch => None,
                };
                let opts = SvgImportOptions {
                    sketch_id: "sketch_preview".to_string(),
                    sketch_name: self.sketch_name.clone(),
                    setup_id: setup_id.to_string(),
                    source_path: stored_path,
                    svg_dpi: self.svg_dpi,
                    units_override,
                    join_tolerance_mm: self.join_tolerance_mm,
                    arc_fit_tolerance_mm: self.arc_fit_tolerance_mm,
                };
                match import_svg_bytes(&self.raw_bytes, &opts) {
                    Ok(mut rep) => {
                        rep.sketch.anchor = SketchAnchor::SetupXy {
                            setup_id: setup_id.to_string(),
                            plane_ref: self.plane_ref,
                            z_offset: ParamLength::from_mm(self.z_offset_mm),
                        };
                        match self
                            .apply_group_transform_to_sketch(&mut rep.sketch, rep.scale_description)
                        {
                            Ok(info) => {
                                self.preview_scale_info = info;
                                self.preview_sketch = Some(rep.sketch);
                            }
                            Err(err) => {
                                self.preview_sketch = None;
                                self.preview_error = Some(err);
                            }
                        }
                    }
                    Err(e) => {
                        self.preview_sketch = None;
                        self.preview_error = Some(e.to_string());
                    }
                }
            }
        }
    }

    /// Loads a vector file from disk and immediately recomputes the live preview while preserving
    /// its portable `source_asset.path` relative to `project_file_path`.
    pub(crate) fn reload_from_disk_for_project(
        &mut self,
        path: PathBuf,
        setup_id: &str,
        project_file_path: Option<&std::path::Path>,
    ) {
        self.load_from_disk_path(path);
        let stored_path = self
            .source_path
            .as_deref()
            .map(|sp| portable_model_path(project_file_path, sp));
        self.recompute_preview(setup_id, stored_path);
    }

    pub fn show(
        &mut self,
        egui_ctx: &egui::Context,
        mctx: VectorModalCtx<'_>,
    ) -> Option<VectorModalAction> {
        if !self.open {
            return None;
        }
        let VectorModalCtx {
            doc_session,
            project_file_path,
            active_setup_idx,
            global_tools,
            logs,
        } = mctx;

        let setup_id = doc_session
            .doc()
            .setups
            .get(active_setup_idx)
            .or_else(|| doc_session.doc().setups.first())
            .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
        let stored_path = self
            .source_path
            .as_deref()
            .map(|sp| portable_model_path(project_file_path, sp));

        if self.dirty_preview {
            self.recompute_preview(&setup_id, stored_path.clone());
        }

        let display_unit = doc_session.doc().display_units;
        let mut keep_open = self.open;
        let mut committed: Option<VectorModalAction> = None;
        let mut cancel_clicked = false;
        let mut add_sketch_clicked = false;
        let mut new_pure_2d_clicked = false;
        let can_commit =
            std::cell::Cell::new(self.preview_sketch.is_some() && self.preview_error.is_none());

        let _ = ModalShell::new(
            "chipcutter_vector_import_modal",
            "Import 2D Vector Drawing (.dxf / .svg)",
        )
        .default_size([560.0, 520.0])
        .min_size([480.0, 380.0])
        .resizable(true)
        .scrollable_body(Some(420.0))
        .show(
            egui_ctx,
            &mut keep_open,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Browse .dxf / .svg…")
                        .on_hover_text(
                            "Choose a 2D AutoCAD DXF or SVG vector drawing file from disk",
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter(
                                "2D Vector Drawings (.dxf, .svg)",
                                &["dxf", "DXF", "svg", "SVG"],
                            )
                            .pick_file()
                    {
                        self.reload_from_disk_for_project(path, &setup_id, project_file_path);
                    }
                    if ui
                        .small_button("Sample Panel (.dxf)")
                        .on_hover_text(
                            "Load the built-in electronics faceplate sample DXF for testing",
                        )
                        .clicked()
                    {
                        self.load_sample_dxf();
                        self.recompute_preview(&setup_id, None);
                    }
                    if ui
                        .small_button("Sample Emblem (.svg)")
                        .on_hover_text(
                            "Load the built-in decorative emblem sample SVG for testing",
                        )
                        .clicked()
                    {
                        self.load_sample_svg();
                        self.recompute_preview(&setup_id, None);
                    }
                });
                ui.weak(format!("Source: {}", self.source_label));
                ui.separator();

                inspector_grid(ui, "vec_import_grid", |ui| {
                    grid_row(
                        ui,
                        "Sketch Name",
                        Some("Name for the imported 2D sketch layer"),
                        |ui| {
                            if ui
                                .text_edit_singleline(&mut self.sketch_name)
                                .on_hover_text("Name for the imported 2D sketch layer")
                                .changed()
                            {
                                self.dirty_preview = true;
                            }
                        },
                    );

                    grid_row(
                        ui,
                        "Sketch Z Plane",
                        Some("Choose which Setup Z datum plane hosts the imported 2D sketch"),
                        |ui| {
                            egui::ComboBox::from_id_salt("vec_plane_ref")
                                .selected_text(self.plane_ref.label())
                                .show_ui(ui, |ui| {
                                    for r in SketchPlaneRef::ALL {
                                        if ui
                                            .selectable_value(&mut self.plane_ref, r, r.label())
                                            .on_hover_text(
                                                "Anchor imported 2D vectors on this Setup Z plane",
                                            )
                                            .changed()
                                        {
                                            self.dirty_preview = true;
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(
                                    "Choose which Setup Z datum plane hosts the imported 2D sketch",
                                );
                            ui.label("ΔZ:").on_hover_text(
                                "Additional Z offset above or below the selected Sketch Z Plane",
                            );
                            if drag_length_mm(
                                ui,
                                "vec_z_offset",
                                &mut self.z_offset_mm,
                                display_unit,
                                -200.0,
                                200.0,
                                0.1,
                                INPUT_COL_WIDTH,
                            ) {
                                self.dirty_preview = true;
                            }
                        },
                    );

                    grid_row(
                        ui,
                        "Units / Scale",
                        Some(
                            "Select physical units or auto-detect scale for the DXF/SVG drawing",
                        ),
                        |ui| {
                            egui::ComboBox::from_id_salt("vec_units_choice")
                                .selected_text(self.units_choice.label())
                                .show_ui(ui, |ui| {
                                    for u in UnitsChoice::ALL {
                                        if ui
                                            .selectable_value(&mut self.units_choice, u, u.label())
                                            .on_hover_text(
                                                "Interpret imported vector coordinates in these physical units",
                                            )
                                            .changed()
                                        {
                                            self.dirty_preview = true;
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(
                                    "Select physical units or auto-detect scale for the DXF/SVG drawing",
                                );
                        },
                    );

                    if self.format == VectorAssetFormat::Svg {
                        grid_row(
                            ui,
                            "SVG Pixel DPI",
                            Some(
                                "Custom SVG pixels-per-inch (DPI) used when SVG coordinates are unitless px",
                            ),
                            |ui| {
                                for (lbl, preset) in [
                                    ("96 (Inkscape/CSS)", 96.0),
                                    ("72 (Illustrator)", 72.0),
                                    ("90", 90.0),
                                ] {
                                    if ui
                                        .selectable_label(
                                            (self.svg_dpi - preset).abs() < 0.05,
                                            lbl,
                                        )
                                        .on_hover_text(format!(
                                            "Set SVG pixel-to-inch density to {preset} DPI"
                                        ))
                                        .clicked()
                                    {
                                        self.svg_dpi = preset;
                                        self.dirty_preview = true;
                                    }
                                }
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut self.svg_dpi)
                                            .speed(1.0)
                                            .range(10.0..=1200.0),
                                    )
                                    .on_hover_text(
                                        "Custom SVG pixels-per-inch (DPI) used when SVG coordinates are unitless px",
                                    )
                                    .changed()
                                {
                                    self.dirty_preview = true;
                                }
                            },
                        );
                    }

                    grid_row(
                        ui,
                        "Join / Arc-Fit Tolerance",
                        Some(
                            "Endpoint gap-stitching tolerance and spline/Bezier circular arc fitting tolerance",
                        ),
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Join:").on_hover_text(
                                    "Maximum gap between open segment endpoints automatically stitched into closed loops",
                                );
                                if drag_length_mm(
                                    ui,
                                    "vec_join_tol",
                                    &mut self.join_tolerance_mm,
                                    display_unit,
                                    0.0,
                                    0.50,
                                    0.002,
                                    INPUT_COL_WIDTH,
                                ) {
                                    self.dirty_preview = true;
                                }

                                ui.separator();
                                ui.label("Arc-Fit Tolerance:").on_hover_text(
                                    "Maximum chord/biarc deviation when converting Bezier splines and curves into true G2/G3 arcs",
                                );
                                if drag_length_mm(
                                    ui,
                                    "vec_arc_fit_tol",
                                    &mut self.arc_fit_tolerance_mm,
                                    display_unit,
                                    0.001,
                                    1.0,
                                    0.002,
                                    INPUT_COL_WIDTH,
                                ) {
                                    self.dirty_preview = true;
                                }
                            });
                        },
                    );

                    grid_row(
                        ui,
                        "Pure-2D Sheet Thickness",
                        Some(
                            "Raw stock sheet thickness used when starting a Pure-2D job from this vector file",
                        ),
                        |ui| {
                            drag_length_mm(
                                ui,
                                "vec_sheet_thick",
                                &mut self.sheet_thickness_mm,
                                display_unit,
                                0.5,
                                200.0,
                                0.25,
                                INPUT_COL_WIDTH,
                            );
                        },
                    );

                    grid_row(
                        ui,
                        "Group Size / Scale",
                        Some(
                            "Scale the entire imported drawing uniformly or fit its bounding box to an exact width or height",
                        ),
                        |ui| {
                            let cur_sz = self
                                .preview_sketch
                                .as_ref()
                                .and_then(|s| s.bounding_box_2d())
                                .map(|b| b.size());
                            let is_scale =
                                self.fit_width_mm.is_none() && self.fit_height_mm.is_none();
                            let is_fit_w = self.fit_width_mm.is_some();
                            let is_fit_h = self.fit_height_mm.is_some();
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .selectable_label(is_scale, "Scale")
                                    .on_hover_text("Apply a uniform scale factor to the whole group")
                                    .clicked()
                                {
                                    self.fit_width_mm = None;
                                    self.fit_height_mm = None;
                                    self.dirty_preview = true;
                                }
                                if ui
                                    .selectable_label(is_fit_w, "Fit W")
                                    .on_hover_text(
                                        "Scale uniformly so group width matches target dimension",
                                    )
                                    .clicked()
                                {
                                    let fallback = cur_sz.map_or(100.0, |s| s.x.max(1.0));
                                    self.uniform_scale = 1.0;
                                    self.fit_width_mm =
                                        Some(self.fit_width_mm.unwrap_or(fallback));
                                    self.fit_height_mm = None;
                                    self.dirty_preview = true;
                                }
                                if ui
                                    .selectable_label(is_fit_h, "Fit H")
                                    .on_hover_text(
                                        "Scale uniformly so group height matches target dimension",
                                    )
                                    .clicked()
                                {
                                    let fallback = cur_sz.map_or(100.0, |s| s.y.max(1.0));
                                    self.uniform_scale = 1.0;
                                    self.fit_height_mm =
                                        Some(self.fit_height_mm.unwrap_or(fallback));
                                    self.fit_width_mm = None;
                                    self.dirty_preview = true;
                                }
                                if let Some(w_mm) = &mut self.fit_width_mm {
                                    if drag_length_mm(
                                        ui,
                                        "vec_fit_width_mm",
                                        w_mm,
                                        display_unit,
                                        -10_000.0,
                                        100_000.0,
                                        0.5,
                                        INPUT_COL_WIDTH,
                                    ) {
                                        self.dirty_preview = true;
                                    }
                                } else if let Some(h_mm) = &mut self.fit_height_mm {
                                    if drag_length_mm(
                                        ui,
                                        "vec_fit_height_mm",
                                        h_mm,
                                        display_unit,
                                        -10_000.0,
                                        100_000.0,
                                        0.5,
                                        INPUT_COL_WIDTH,
                                    ) {
                                        self.dirty_preview = true;
                                    }
                                } else if ui
                                    .add_sized(
                                        [INPUT_COL_WIDTH, 20.0],
                                        egui::DragValue::new(&mut self.uniform_scale)
                                            .speed(0.05)
                                            .max_decimals(4)
                                            .suffix("x"),
                                    )
                                    .on_hover_text(
                                        "Uniform scale factor (> 0.0) applied around the group center",
                                    )
                                    .changed()
                                {
                                    self.dirty_preview = true;
                                }
                            });
                        },
                    );

                    grid_row(
                        ui,
                        "Group Placement",
                        Some("Optionally center the imported drawing at (0, 0) and rotate CCW"),
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .checkbox(&mut self.center_at_origin, "Center at (0,0)")
                                    .on_hover_text(
                                        "Translate the scaled group bounding-box center to (0, 0)",
                                    )
                                    .changed()
                                {
                                    self.dirty_preview = true;
                                }
                                ui.separator();
                                ui.label("Rotate:");
                                if ui
                                    .add_sized(
                                        [72.0, 20.0],
                                        egui::DragValue::new(&mut self.rotation_deg)
                                            .speed(1.0)
                                            .range(-360.0..=360.0)
                                            .max_decimals(2)
                                            .suffix(" deg"),
                                    )
                                    .on_hover_text("CCW rotation around group center (degrees)")
                                    .changed()
                                {
                                    self.dirty_preview = true;
                                }
                                if self.has_active_group_transform()
                                    && ui
                                        .small_button("Reset")
                                        .on_hover_text("Reset group scale, rotation, and centering")
                                        .clicked()
                                {
                                    self.reset_group_transform();
                                }
                            });
                        },
                    );
                });

                if self.format == VectorAssetFormat::Dxf && !self.available_layers.is_empty() {
                    ui.add_space(4.0);
                    ui.strong("DXF Layer Filter:");
                    ui.horizontal_wrapped(|ui| {
                        for lname in self.available_layers.clone() {
                            let mut on = self.enabled_layers.contains(&lname);
                            if ui
                                .checkbox(&mut on, &lname)
                                .on_hover_text(format!(
                                    "Include or exclude DXF layer '{lname}' in the imported sketch"
                                ))
                                .changed()
                            {
                                if on {
                                    self.enabled_layers.insert(lname);
                                } else {
                                    self.enabled_layers.remove(&lname);
                                }
                                self.dirty_preview = true;
                            }
                        }
                    });
                }

                if self.dirty_preview {
                    self.recompute_preview(&setup_id, stored_path);
                }

                ui.add_space(4.0);
                if let Some(err) = &self.preview_error {
                    inline_banner(ui, BannerKind::Error, err);
                } else if let Some(sk) = &self.preview_sketch {
                    let aabb = sk.bounding_box_2d().unwrap_or_else(|| sk.exact_aabb());
                    let sz = aabb.size();
                    let ctr = aabb.center();
                    let islands: usize = sk.regions.iter().map(|r| r.islands_cw.len()).sum();
                    let healed_gaps = sk
                        .diagnostics
                        .iter()
                        .filter(|d| d.kind == SketchDiagnosticKind::HealedEndpointGap)
                        .count();

                    static_card(ui, Some("Live Geometry & Scale Preview"), |ui| {
                        ui.label(format!("Scale Policy: {}", self.preview_scale_info));
                        ui.label(format!(
                            "Group Bounds: {} x {} (Center: {}, {})",
                            display_unit.format_length(sz.x),
                            display_unit.format_length(sz.y),
                            display_unit.format_length(ctr.x),
                            display_unit.format_length(ctr.y)
                        ));
                        ui.label(format!(
                            "Entities:     {} total ({} circles, {} closed loops, {} open chains)",
                            sk.entities.len(),
                            sk.circle_count(),
                            sk.closed_loop_count(),
                            sk.open_chain_count()
                        ));
                        ui.label(format!(
                            "Regions:      {} closed machinable region(s), {} interior island(s)",
                            sk.regions.len(),
                            islands
                        ));
                        if healed_gaps > 0 {
                            ui.add_space(2.0);
                            inline_banner(
                                ui,
                                BannerKind::Clean,
                                format!(
                                    "Gap-Healer: closed {healed_gaps} micro-gap(s) within {}.",
                                    display_unit.format_length(self.join_tolerance_mm)
                                ),
                            );
                        }
                        if sk.open_chain_count() > 0 {
                            ui.add_space(2.0);
                            inline_banner(
                                ui,
                                BannerKind::Warn,
                                format!(
                                    "Note: {} unclosed open chain(s) remain (usable for 2D Contour / Engraving).",
                                    sk.open_chain_count()
                                ),
                            );
                        }
                    });
                }
                can_commit.set(self.preview_sketch.is_some() && self.preview_error.is_none());
            },
            |ui| {
                modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        ui.add_enabled_ui(can_commit.get(), |ui| {
                            if primary_button(ui, "Add Sketch to Current Project")
                                .on_hover_text(
                                    "Append this 2D Sketch Layer to the current project (works on both 3D STEP and Pure-2D jobs!)",
                                )
                                .clicked()
                            {
                                add_sketch_clicked = true;
                            }
                            if ui
                                .button("Start New Pure-2D Sheet Job")
                                .on_hover_text(
                                    "Create a fresh Pure-2D CNC sheet job (zero STEP files required) sized around this 2D drawing",
                                )
                                .clicked()
                            {
                                new_pure_2d_clicked = true;
                            }
                        });
                        if ui
                            .button("Cancel")
                            .on_hover_text("Close the 2D vector import dialog without importing")
                            .clicked()
                        {
                            cancel_clicked = true;
                        }
                    },
                );
            },
        );

        if let Some(sk) = &self.preview_sketch {
            if add_sketch_clicked {
                let mut final_sk = sk.clone();
                final_sk.id.clear();
                let proj_dir = project_file_path.and_then(std::path::Path::parent);
                let custom_fonts = doc_session.doc().load_custom_fonts(proj_dir);
                let mut qctx = QueryContext::empty().with_tool_library(global_tools);
                if let Some(dir) = proj_dir {
                    qctx = qctx.with_project_dir(dir);
                }
                if !custom_fonts.is_empty() {
                    qctx = qctx.with_custom_fonts(&custom_fonts);
                }
                if let Ok(CommandOutcome::SketchAdded { name: sk_name, .. }) = doc_session
                    .execute_with_context(
                        ProjectCommand::AddSketch {
                            sketch: Box::new(final_sk),
                            initial_transform: None,
                            undo_label: Some("Import 2D Sketch Layer".to_string()),
                        },
                        &qctx,
                    )
                {
                    logs.push(format!("Imported 2D Sketch Layer '{sk_name}'."));
                    committed = Some(VectorModalAction::AppendedSketch {
                        sketch_name: sk_name,
                    });
                }
            } else if new_pure_2d_clicked {
                let fresh = ProjectDocument::new_pure_2d_sheet(
                    &self.sketch_name,
                    self.sheet_thickness_mm,
                    display_unit,
                    &global_tools.tools,
                );
                let mut final_sk = sk.clone();
                final_sk.id = "sketch_1".to_string();
                final_sk.anchor = SketchAnchor::SetupXy {
                    setup_id: "setup_1".to_string(),
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: ParamLength::from_mm(0.0),
                };
                let job_name = fresh.project_name.clone();
                let mut fresh_session = ProjectSession::new(fresh);
                let _ = fresh_session.execute(ProjectCommand::AddSketch {
                    sketch: Box::new(final_sk),
                    initial_transform: None,
                    undo_label: None,
                });
                *doc_session = ProjectSession::new(fresh_session.doc().clone());
                logs.push(format!(
                    "Created Pure-2D CNC job '{job_name}' ({:.1} mm sheet).",
                    self.sheet_thickness_mm
                ));
                committed = Some(VectorModalAction::CreatedPure2dJob {
                    project_name: job_name,
                });
            }
        }

        if cancel_clicked || committed.is_some() {
            keep_open = false;
        }
        self.open = keep_open;
        committed
    }

    /// Dialog-free headless DXF import routing through [`VectorImportModalState`] and appending
    /// the resulting [`SketchLayer`] onto `doc_session` via [`ProjectCommand::AddSketch`].
    pub(crate) fn import_dxf_headless(
        &mut self,
        bytes: &[u8],
        opts: DxfImportOptions,
        doc_session: &mut ProjectSession,
        logs: &mut Vec<String>,
    ) -> Result<DxfImportReport, String> {
        let mut rep = import_dxf_bytes(bytes, &opts).map_err(|e| {
            let msg = e.to_string();
            self.preview_error = Some(msg.clone());
            self.preview_sketch = None;
            msg
        })?;
        self.format = VectorAssetFormat::Dxf;
        self.source_path = opts.source_path.as_ref().map(PathBuf::from);
        self.source_label = opts
            .source_path
            .clone()
            .unwrap_or_else(|| format!("{} (headless DXF)", opts.sketch_name));
        self.raw_bytes = bytes.to_vec();
        self.sketch_name = rep.sketch.name.clone();
        self.join_tolerance_mm = opts.join_tolerance_mm;
        self.arc_fit_tolerance_mm = opts.arc_fit_tolerance_mm;
        self.available_layers = rep.available_layers.clone();
        self.enabled_layers = rep.available_layers.iter().cloned().collect();
        let base_info = rep.detected_dxf_units.clone();
        self.preview_scale_info = self
            .apply_group_transform_to_sketch(&mut rep.sketch, base_info)
            .inspect_err(|err| {
                self.preview_error = Some(err.clone());
                self.preview_sketch = None;
            })?;
        self.preview_error = None;
        self.dirty_preview = false;

        self.commit_sketch_headless(&mut rep.sketch, doc_session, logs)?;
        self.preview_sketch = Some(rep.sketch.clone());
        Ok(rep)
    }

    /// Dialog-free headless SVG import routing through [`VectorImportModalState`] and appending
    /// the resulting [`SketchLayer`] onto `doc_session` via [`ProjectCommand::AddSketch`].
    pub(crate) fn import_svg_headless(
        &mut self,
        bytes: &[u8],
        opts: SvgImportOptions,
        doc_session: &mut ProjectSession,
        logs: &mut Vec<String>,
    ) -> Result<SvgImportReport, String> {
        let mut rep = import_svg_bytes(bytes, &opts).map_err(|e| {
            let msg = e.to_string();
            self.preview_error = Some(msg.clone());
            self.preview_sketch = None;
            msg
        })?;
        self.format = VectorAssetFormat::Svg;
        self.source_path = opts.source_path.as_ref().map(PathBuf::from);
        self.source_label = opts
            .source_path
            .clone()
            .unwrap_or_else(|| format!("{} (headless SVG)", opts.sketch_name));
        self.raw_bytes = bytes.to_vec();
        self.sketch_name = rep.sketch.name.clone();
        self.svg_dpi = opts.svg_dpi;
        self.join_tolerance_mm = opts.join_tolerance_mm;
        self.arc_fit_tolerance_mm = opts.arc_fit_tolerance_mm;
        self.available_layers.clear();
        self.enabled_layers.clear();
        let base_info = rep.scale_description.clone();
        self.preview_scale_info = self
            .apply_group_transform_to_sketch(&mut rep.sketch, base_info)
            .inspect_err(|err| {
                self.preview_error = Some(err.clone());
                self.preview_sketch = None;
            })?;
        self.preview_error = None;
        self.dirty_preview = false;

        self.commit_sketch_headless(&mut rep.sketch, doc_session, logs)?;
        self.preview_sketch = Some(rep.sketch.clone());
        Ok(rep)
    }

    fn commit_sketch_headless(
        &self,
        sketch: &mut SketchLayer,
        doc_session: &mut ProjectSession,
        logs: &mut Vec<String>,
    ) -> Result<(), String> {
        if sketch.id.trim().is_empty()
            || doc_session.doc().sketches.iter().any(|s| s.id == sketch.id)
        {
            sketch.id.clear();
        }
        let custom_fonts = doc_session.doc().load_custom_fonts(None);
        let mut qctx = QueryContext::empty();
        if !custom_fonts.is_empty() {
            qctx = qctx.with_custom_fonts(&custom_fonts);
        }
        let outcome = doc_session
            .execute_with_context(
                ProjectCommand::AddSketch {
                    sketch: Box::new(sketch.clone()),
                    initial_transform: None,
                    undo_label: Some("Import 2D Sketch Layer".to_string()),
                },
                &qctx,
            )
            .map_err(|e| e.to_string())?;
        if let CommandOutcome::SketchAdded {
            sketch_id,
            name: sk_name,
            ..
        } = outcome
        {
            sketch.id = sketch_id;
            logs.push(format!("Imported 2D Sketch Layer '{sk_name}'."));
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::DisplayUnit;
    use chip_project::{ProjectCommand, ProjectDocument, ProjectSession};
    use chip_tools::default_starter_tool_library;

    use super::{VectorImportModalState, VectorModalCtx};

    fn collect_texts(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
        fn visit(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        visit(s, out);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            visit(&cs.shape, out);
        }
    }

    #[test]
    fn vector_import_modal_renders_unit_aware_arc_fit_tolerance_beside_join_tolerance() {
        let ctx = egui::Context::default();
        let mut modal = VectorImportModalState {
            open: true,
            arc_fit_tolerance_mm: 0.025,
            ..Default::default()
        };
        let mut project = ProjectDocument::new("Vector Modal Test");
        project.display_units = DisplayUnit::Millimeter;
        let tools = default_starter_tool_library();
        let mut session = ProjectSession::new(project);
        let mut logs = Vec::new();

        // Warmup frame so egui::Window completes initial auto-sizing before measuring text shapes
        let mut warmup = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 700.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = modal.show(
                    ui.ctx(),
                    VectorModalCtx {
                        doc_session: &mut session,
                        project_file_path: None,
                        active_setup_idx: 0,
                        global_tools: &tools,
                        logs: &mut logs,
                    },
                );
            },
        );
        warmup.textures_delta.clear();

        let mut out_mm = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 700.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = modal.show(
                    ui.ctx(),
                    VectorModalCtx {
                        doc_session: &mut session,
                        project_file_path: None,
                        active_setup_idx: 0,
                        global_tools: &tools,
                        logs: &mut logs,
                    },
                );
            },
        );
        out_mm.textures_delta.clear();
        let mut texts_mm = Vec::new();
        collect_texts(&out_mm.shapes, &mut texts_mm);
        assert!(
            texts_mm.iter().any(|t| t.contains("Arc-Fit Tolerance")),
            "expected Arc-Fit Tolerance widget in vector import modal, got: {texts_mm:?}"
        );
        assert!(
            texts_mm.iter().any(|t| t == "0.025") && texts_mm.iter().any(|t| t == " mm"),
            "expected arc_fit_tolerance_mm formatted in mm, got: {texts_mm:?}"
        );

        // Switch project display units to Inch and verify unit conversion at UI boundary
        session
            .execute(ProjectCommand::UpdateProjectProperties {
                name: None,
                display_units: Some(DisplayUnit::Inch),
                workpiece_material: None,
                machine_id: None,
                machine_definition: None,
                sync_setups: false,
                apply_matching_presets: false,
                undo_label: None,
                undo_coalesce_key: None,
            })
            .expect("switch units");
        let mut out_in = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 700.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = modal.show(
                    ui.ctx(),
                    VectorModalCtx {
                        doc_session: &mut session,
                        project_file_path: None,
                        active_setup_idx: 0,
                        global_tools: &tools,
                        logs: &mut logs,
                    },
                );
            },
        );
        out_in.textures_delta.clear();
        let mut texts_in = Vec::new();
        collect_texts(&out_in.shapes, &mut texts_in);
        assert!(
            texts_in.iter().any(|t| t == "0.001" || t == "0.0010")
                && texts_in.iter().any(|t| t == " in"),
            "expected arc_fit_tolerance_mm (0.025 mm ~= 0.0010 in) formatted in inches, got: {texts_in:?}"
        );
    }

    #[test]
    fn vector_import_modal_scales_fits_centers_and_rejects_non_positive_inputs() {
        let ctx = egui::Context::default();
        let mut modal = VectorImportModalState {
            open: true,
            ..Default::default()
        };
        let mut project = ProjectDocument::new("Vector Scale Test");
        project.display_units = DisplayUnit::Millimeter;
        let tools = default_starter_tool_library();
        let mut session = ProjectSession::new(project);
        let mut logs = Vec::new();

        let mut run_one = |m: &mut VectorImportModalState| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 700.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = m.show(
                        ui.ctx(),
                        VectorModalCtx {
                            doc_session: &mut session,
                            project_file_path: None,
                            active_setup_idx: 0,
                            global_tools: &tools,
                            logs: &mut logs,
                        },
                    );
                },
            );
            out.textures_delta.clear();
            out
        };

        let _ = run_one(&mut modal);
        let (base_w, base_h) = modal
            .preview_bounding_box_mm()
            .expect("baseline preview bbox");
        assert!(base_w > 1.0 && base_h > 1.0);

        // Uniform 2x scale + center at origin
        modal.uniform_scale = 2.0;
        modal.center_at_origin = true;
        modal.mark_preview_dirty();
        let _ = run_one(&mut modal);
        let (scaled_w, scaled_h) = modal
            .preview_bounding_box_mm()
            .expect("scaled preview bbox");
        assert!((scaled_w - base_w * 2.0).abs() < 1e-3);
        assert!((scaled_h - base_h * 2.0).abs() < 1e-3);
        let ctr = modal
            .preview_sketch()
            .and_then(|s| s.bounding_box_2d())
            .expect("scaled bbox")
            .center();
        assert!(
            ctr.length() < 1e-3,
            "expected centered at (0,0), got {ctr:?}"
        );

        // Fit width to 200 mm
        modal.uniform_scale = 1.0;
        modal.fit_width_mm = Some(200.0);
        modal.mark_preview_dirty();
        let _ = run_one(&mut modal);
        let (fit_w, _) = modal.preview_bounding_box_mm().expect("fit width bbox");
        assert!((fit_w - 200.0).abs() < 1e-3, "got fit_w={fit_w}");

        // Invalid non-positive scale
        modal.fit_width_mm = None;
        modal.uniform_scale = 0.0;
        modal.mark_preview_dirty();
        let out_err = run_one(&mut modal);
        assert!(modal.preview_error().is_some());
        assert!(modal.preview_sketch().is_none());
        let mut texts = Vec::new();
        collect_texts(&out_err.shapes, &mut texts);
        assert!(
            texts.iter().any(|t| t.contains("positive")),
            "expected inline validation error banner, got: {texts:?}"
        );
    }

    #[test]
    fn vector_import_modal_10_frame_layout_stability_and_no_missing_glyphs() {
        let ctx = egui::Context::default();
        let mut modal = VectorImportModalState {
            open: true,
            uniform_scale: 1.5,
            center_at_origin: true,
            rotation_deg: 15.0,
            ..Default::default()
        };
        let mut project = ProjectDocument::new("Vector Stability Test");
        project.display_units = DisplayUnit::Millimeter;
        let tools = default_starter_tool_library();
        let mut session = ProjectSession::new(project);
        let mut logs = Vec::new();

        let forbidden = ['☑', '☐', '▾', '▸', '↳', '✓', '\u{FFFD}'];
        let mut settled_size: Option<egui::Vec2> = None;

        for frame in 0..10 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 760.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = modal.show(
                        ui.ctx(),
                        VectorModalCtx {
                            doc_session: &mut session,
                            project_file_path: None,
                            active_setup_idx: 0,
                            global_tools: &tools,
                            logs: &mut logs,
                        },
                    );
                },
            );
            out.textures_delta.clear();

            let mut texts = Vec::new();
            collect_texts(&out.shapes, &mut texts);
            for t in &texts {
                for ch in forbidden {
                    assert!(
                        !t.contains(ch),
                        "forbidden/missing glyph {ch:?} found in frame {frame}: {t:?}"
                    );
                }
            }

            #[allow(deprecated)]
            let win_id = egui::Id::new("chipcutter_vector_import_modal");
            if let Some(win_rect) = ctx.memory(|m| m.area_rect(win_id)) {
                let sz = win_rect.size();
                if frame >= 2 {
                    if let Some(prev) = settled_size {
                        assert!(
                            (sz.x - prev.x).abs() <= 1.0 && (sz.y - prev.y).abs() <= 1.0,
                            "modal layout crept on frame {frame}: prev={prev:?}, cur={sz:?}"
                        );
                    } else {
                        settled_size = Some(sz);
                    }
                }
            }
        }
        assert!(
            settled_size.is_some(),
            "expected modal area rect to be recorded"
        );
    }

    fn find_text_pos(shape: &egui::epaint::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == needle => {
                Some(t.galley.rect.translate(t.pos.to_vec2()).center())
            }
            egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| find_text_pos(s, needle)),
            _ => None,
        }
    }

    fn click_pos(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn switching_from_invalid_scale_to_fit_w_or_fit_h_recovers_valid_preview() {
        let ctx = egui::Context::default();
        let mut modal = VectorImportModalState {
            open: true,
            ..Default::default()
        };
        let mut project = ProjectDocument::new("Fit Recovery Test");
        project.display_units = DisplayUnit::Millimeter;
        let tools = default_starter_tool_library();
        let mut session = ProjectSession::new(project);
        let mut logs = Vec::new();

        let mut run_frame = |m: &mut VectorImportModalState, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 760.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = m.show(
                        ui.ctx(),
                        VectorModalCtx {
                            doc_session: &mut session,
                            project_file_path: None,
                            active_setup_idx: 0,
                            global_tools: &tools,
                            logs: &mut logs,
                        },
                    );
                },
            );
            out.textures_delta.clear();
            out
        };

        let _ = run_frame(&mut modal, vec![]);

        // 1. Enter invalid scale = 0.0 -> preview enters InvalidScale error state.
        modal.uniform_scale = 0.0;
        modal.mark_preview_dirty();
        let out_err = run_frame(&mut modal, vec![]);
        assert!(modal.preview_error().is_some());

        // Click "Fit W" -> must recover immediately with uniform_scale reset to 1.0 and valid preview.
        let fit_w_btn = out_err
            .shapes
            .iter()
            .find_map(|cs| find_text_pos(&cs.shape, "Fit W"))
            .expect("Fit W button must render");
        let _ = run_frame(&mut modal, click_pos(fit_w_btn));
        let _ = run_frame(&mut modal, vec![]);
        assert!(
            modal.preview_error().is_none(),
            "Fit W must clear InvalidScale error, got: {:?}",
            modal.preview_error()
        );
        assert!(modal.preview_sketch().is_some());
        assert!((modal.uniform_scale - 1.0).abs() < 1e-9);

        // 2. Programmatically set invalid negative scale alongside Fit H -> build_group_transform
        //    must still produce valid Fit H preview (and clicking Fit H resets uniform_scale).
        modal.fit_width_mm = None;
        modal.fit_height_mm = None;
        modal.uniform_scale = -1.0;
        modal.mark_preview_dirty();
        let out_neg = run_frame(&mut modal, vec![]);
        assert!(modal.preview_error().is_some());

        let fit_h_btn = out_neg
            .shapes
            .iter()
            .find_map(|cs| find_text_pos(&cs.shape, "Fit H"))
            .expect("Fit H button must render");
        let _ = run_frame(&mut modal, click_pos(fit_h_btn));
        let _ = run_frame(&mut modal, vec![]);
        assert!(
            modal.preview_error().is_none(),
            "Fit H must clear InvalidScale error, got: {:?}",
            modal.preview_error()
        );
        assert!(modal.preview_sketch().is_some());
        assert!((modal.uniform_scale - 1.0).abs() < 1e-9);
    }

    #[test]
    fn in_modal_browse_preserves_portable_source_asset_path() {
        let unique = format!(
            "chipcutter_vec_browse_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let tmp_dir = std::env::temp_dir().join(unique);
        let assets_dir = tmp_dir.join("vectors");
        std::fs::create_dir_all(&assets_dir).expect("create temp dir");
        let dxf_path = assets_dir.join("front_panel.dxf");
        std::fs::write(&dxf_path, super::sample_router_panel_dxf()).expect("write temp dxf");
        let project_path = tmp_dir.join("job.chip.toml");

        let mut modal = VectorImportModalState {
            open: true,
            ..Default::default()
        };
        modal.reload_from_disk_for_project(dxf_path.clone(), "setup_1", Some(&project_path));

        assert!(modal.preview_error().is_none());
        let sk = modal
            .preview_sketch()
            .expect("preview sketch must be built after browse");
        let asset = sk
            .source_asset
            .as_ref()
            .expect("source_asset must be populated");
        assert_eq!(
            asset.path.as_str(),
            "vectors/front_panel.dxf",
            "portable relative source_asset.path must be preserved after in-modal browse"
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
