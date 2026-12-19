use std::collections::BTreeMap;
use std::sync::Arc;

use chip_cad::CadDocument;
use chip_cam::{
    GrainDirectionRule, MirrorPlane, PartPatternSpec, PartSelector, Setup, SetupPartPlacement,
    SheetNestQuantity, SheetNestReport, SheetNestSpec,
};
use chip_math::DisplayUnit;
use chip_project::ModelEntry;

use crate::{
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, COMBO_COL_WIDTH, INPUT_COL_WIDTH, badge_pill, drag_angle_deg,
        drag_length_mm, grid_row, inline_banner, inspector_grid,
    },
};

use super::part_placements_card::{
    PartPlacementBatchAction, effective_placements_for_setup, part_display_label,
};

/// Active sub-section inside the Setup Inspector's **Patterns & 2D Sheet Nesting** card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NestingCardSection {
    #[default]
    Patterns,
    SheetNesting,
}

/// Interactive pattern generator mode selected in the Setup Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuiPatternMode {
    #[default]
    Rectangular2D,
    Polar2D,
    Mirror,
}

impl GuiPatternMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rectangular2D => "Rectangular 2D",
            Self::Polar2D => "Polar",
            Self::Mirror => "Mirror",
        }
    }
}

/// Symmetry axis choice for the Setup Inspector's Mirror pattern tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuiMirrorAxis {
    #[default]
    X,
    Y,
    XY,
}

impl GuiMirrorAxis {
    pub const fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::XY => "XY",
        }
    }
}

/// Interactive grain-direction selector backing [`GrainDirectionRule`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuiGrainMode {
    #[default]
    Locked0,
    GrainParallel0Or180,
    Orthogonal90,
    FreeAngle,
}

impl GuiGrainMode {
    pub const ALL: [Self; 4] = [
        Self::Locked0,
        Self::GrainParallel0Or180,
        Self::Orthogonal90,
        Self::FreeAngle,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Locked0 => "Locked 0 deg",
            Self::GrainParallel0Or180 => "Grain Parallel 0/180",
            Self::Orthogonal90 => "Orthogonal 90",
            Self::FreeAngle => "Free Angle",
        }
    }

    pub fn from_rule(rule: GrainDirectionRule) -> (Self, f64) {
        match rule {
            GrainDirectionRule::Locked0 => (Self::Locked0, 15.0),
            GrainDirectionRule::GrainParallel0Or180 => (Self::GrainParallel0Or180, 15.0),
            GrainDirectionRule::Orthogonal90 => (Self::Orthogonal90, 15.0),
            GrainDirectionRule::FreeAngleStep { step_deg } => {
                let clamped = if step_deg.is_finite() {
                    step_deg.clamp(1.0, 180.0)
                } else {
                    15.0
                };
                (Self::FreeAngle, clamped)
            }
        }
    }

    pub fn to_rule(self, step_deg: f64) -> GrainDirectionRule {
        match self {
            Self::Locked0 => GrainDirectionRule::Locked0,
            Self::GrainParallel0Or180 => GrainDirectionRule::GrainParallel0Or180,
            Self::Orthogonal90 => GrainDirectionRule::Orthogonal90,
            Self::FreeAngle => GrainDirectionRule::FreeAngleStep {
                step_deg: if step_deg.is_finite() {
                    step_deg.clamp(1.0, 180.0)
                } else {
                    15.0
                },
            },
        }
    }
}

/// Per-setup ephemeral form state for Pattern Generation and 2D Sheet Nesting.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupNestingFormState {
    pub active_section: NestingCardSection,
    // Pattern Generator controls
    pub pattern_mode: GuiPatternMode,
    pub pattern_source_selector: Option<String>,
    pub rect_count_x: u32,
    pub rect_count_y: u32,
    pub rect_spacing_x_mm: f64,
    pub rect_spacing_y_mm: f64,
    pub rect_alternating_mirror_x: bool,
    pub polar_count: u32,
    pub polar_center_x_mm: f64,
    pub polar_center_y_mm: f64,
    pub polar_radius_mm: f64,
    pub polar_start_angle_deg: f64,
    pub polar_sweep_deg: f64,
    pub polar_rotate_instances: bool,
    pub mirror_axis: GuiMirrorAxis,
    pub mirror_offset_mm: f64,
    pub mirror_keep_original: bool,
    pub last_pattern_error: Option<String>,
    // 2D Sheet Nesting controls
    pub sheet_width_mm: f64,
    pub sheet_height_mm: f64,
    pub border_margin_mm: f64,
    pub min_spacing_mm: f64,
    pub tool_diameter_mm: f64,
    pub grain_mode: GuiGrainMode,
    pub grain_step_deg: f64,
    pub allow_mirror: bool,
    pub sync_stock: bool,
    pub quantities: BTreeMap<String, u32>,
    pub last_nest_report: Option<SheetNestReport>,
    pub last_nest_error: Option<String>,
    pub seeded_from_setup: bool,
}

impl Default for SetupNestingFormState {
    fn default() -> Self {
        Self {
            active_section: NestingCardSection::Patterns,
            pattern_mode: GuiPatternMode::Rectangular2D,
            pattern_source_selector: None,
            rect_count_x: 2,
            rect_count_y: 2,
            rect_spacing_x_mm: 60.0,
            rect_spacing_y_mm: 60.0,
            rect_alternating_mirror_x: false,
            polar_count: 4,
            polar_center_x_mm: 0.0,
            polar_center_y_mm: 0.0,
            polar_radius_mm: 50.0,
            polar_start_angle_deg: 0.0,
            polar_sweep_deg: 360.0,
            polar_rotate_instances: true,
            mirror_axis: GuiMirrorAxis::X,
            mirror_offset_mm: 0.0,
            mirror_keep_original: true,
            last_pattern_error: None,
            sheet_width_mm: 300.0,
            sheet_height_mm: 200.0,
            border_margin_mm: 5.0,
            min_spacing_mm: 8.0,
            tool_diameter_mm: 6.0,
            grain_mode: GuiGrainMode::Locked0,
            grain_step_deg: 15.0,
            allow_mirror: false,
            sync_stock: false,
            quantities: BTreeMap::new(),
            last_nest_report: None,
            last_nest_error: None,
            seeded_from_setup: false,
        }
    }
}

impl SetupNestingFormState {
    /// Seeds nesting form fields once from `setup.sheet_nest` when opening a saved project.
    pub fn seed_from_setup_if_needed(&mut self, setup: &Setup) {
        if self.seeded_from_setup {
            return;
        }
        self.seeded_from_setup = true;
        if let Some(spec) = &setup.sheet_nest {
            self.sheet_width_mm = spec.sheet_width_mm;
            self.sheet_height_mm = spec.sheet_height_mm;
            self.border_margin_mm = spec.border_margin_mm;
            self.min_spacing_mm = spec.part_spacing_mm;
            self.tool_diameter_mm = spec.tool_diameter_mm.unwrap_or(0.0);
            let (gm, step) = GuiGrainMode::from_rule(spec.grain_rule);
            self.grain_mode = gm;
            self.grain_step_deg = step;
            self.allow_mirror = spec.allow_mirror;
            self.sync_stock = spec.sync_stock;
            for q in &spec.quantities {
                self.quantities
                    .insert(q.part.to_selector_string(), q.quantity.clamp(1, 64));
            }
        }
    }

    /// Formats the compact status summary string for [`Self::last_nest_report`].
    #[must_use]
    pub fn last_nest_status_text(&self) -> Option<String> {
        self.last_nest_report
            .as_ref()
            .map(format_nest_report_summary)
    }
}

/// Per-tab container storing [`SetupNestingFormState`] keyed by `Setup.id`.
///
/// Owned by [`crate::app::ProjectTab`] (via `SelectionAndPickState`) so switching tabs never
/// leaks draft pattern/nesting inputs or sheet-nest reports across open projects.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SetupNestingUiState {
    pub by_setup_id: BTreeMap<String, SetupNestingFormState>,
}

impl SetupNestingUiState {
    pub fn for_setup_mut(&mut self, setup_id: &str) -> &mut SetupNestingFormState {
        self.by_setup_id.entry(setup_id.to_string()).or_default()
    }

    #[must_use]
    pub fn for_setup(&self, setup_id: &str) -> Option<&SetupNestingFormState> {
        self.by_setup_id.get(setup_id)
    }
}

/// Formats the canonical utilization + overflow status strip text for a [`SheetNestReport`].
#[must_use]
pub fn format_nest_report_summary(report: &SheetNestReport) -> String {
    let total_overflow: u32 = report
        .unplaced_overflow
        .iter()
        .map(|o| o.unplaced_count)
        .sum();
    if total_overflow == 0 {
        format!(
            "Nested {}/{} parts | Sheet utilization: {:.1}%",
            report.placed_count, report.requested_count, report.utilization_pct
        )
    } else {
        format!(
            "Nested {}/{} parts ({total_overflow} overflow) | Sheet utilization: {:.1}%",
            report.placed_count, report.requested_count, report.utilization_pct
        )
    }
}

/// Deferred pattern action payload dispatched by `show_setup_inspector`.
#[derive(Debug, Clone)]
pub(super) enum GuiPatternApplyRequest {
    Single(PartPatternSpec),
    MirrorXY {
        source: PartSelector,
        offset_mm: f64,
        keep_original: bool,
    },
}

pub(super) struct NestingPatternsCardCtx<'a> {
    pub(super) setup: &'a Setup,
    pub(super) setup_idx: usize,
    pub(super) part_models: &'a [ModelEntry],
    pub(super) part_cads: &'a BTreeMap<String, Arc<CadDocument>>,
    pub(super) display_unit: DisplayUnit,
    pub(super) nesting_ui: &'a mut SetupNestingUiState,
    pub(super) batch_action: &'a mut Option<PartPlacementBatchAction>,
}

/// Collects stable base (non-derived) source parts eligible for patterning or nesting.
fn collect_base_source_parts(
    setup: &Setup,
    part_models: &[ModelEntry],
    part_cads: &BTreeMap<String, Arc<CadDocument>>,
) -> Vec<(PartSelector, String)> {
    let effective = effective_placements_for_setup(setup, part_models, part_cads);
    let mut base: Vec<&SetupPartPlacement> = effective
        .iter()
        .filter(|p| p.pattern_id.is_none() && p.instance_id.is_none())
        .collect();
    if base.is_empty() {
        base = effective.iter().collect();
    }

    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for pl in base {
        let sel = PartSelector {
            model_id: pl.model_id.clone(),
            body_index: pl.body_index,
            instance_id: None,
        };
        let key_str = sel.to_selector_string();
        if seen.insert(key_str) {
            let pk = sel.to_part_key();
            let label = part_display_label(&pk, part_models, part_cads);
            out.push((sel, label));
        }
    }
    out
}

/// Renders the Setup Inspector's **Patterns & 2D Sheet Nesting** card body.
pub(super) fn render_nesting_patterns_card(
    ui: &mut egui::Ui,
    ctx: &mut NestingPatternsCardCtx<'_>,
) {
    let tok = ThemeTokens::from_ui(ui);
    let setup_idx = ctx.setup_idx;
    let source_parts = collect_base_source_parts(ctx.setup, ctx.part_models, ctx.part_cads);

    if source_parts.is_empty() {
        ui.colored_label(
            tok.text_muted,
            "Load at least one 3D part model to use patterns or 2D sheet nesting.",
        );
        return;
    }

    let form = ctx.nesting_ui.for_setup_mut(&ctx.setup.id);
    form.seed_from_setup_if_needed(ctx.setup);

    // Ensure source selector defaults to first valid base part
    let valid_source = form
        .pattern_source_selector
        .as_ref()
        .is_some_and(|sel_str| {
            source_parts
                .iter()
                .any(|(s, _)| s.to_selector_string() == *sel_str)
        });
    if !valid_source && let Some((first_sel, _)) = source_parts.first() {
        form.pattern_source_selector = Some(first_sel.to_selector_string());
    }

    // Ensure every source part has an entry in `form.quantities`
    for (sel, _) in &source_parts {
        form.quantities.entry(sel.to_selector_string()).or_insert(1);
    }

    // Section switcher bar
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.selectable_value(
            &mut form.active_section,
            NestingCardSection::Patterns,
            "Pattern Generator",
        )
        .on_hover_text("Create rectangular 2D arrays, polar arrays, or mirrored part instances");
        ui.selectable_value(
            &mut form.active_section,
            NestingCardSection::SheetNesting,
            "2D Sheet Nesting",
        )
        .on_hover_text("Pack multiple parts and quantities onto a fixed 2D sheet with grain rules");
    });

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    match form.active_section {
        NestingCardSection::Patterns => {
            render_pattern_generator_section(
                ui,
                ctx.setup,
                setup_idx,
                &source_parts,
                ctx.display_unit,
                form,
                ctx.batch_action,
            );
        }
        NestingCardSection::SheetNesting => {
            render_sheet_nesting_section(
                ui,
                ctx.setup,
                setup_idx,
                &source_parts,
                ctx.display_unit,
                form,
                ctx.batch_action,
            );
        }
    }
}

fn render_pattern_generator_section(
    ui: &mut egui::Ui,
    setup: &Setup,
    setup_idx: usize,
    source_parts: &[(PartSelector, String)],
    display_unit: DisplayUnit,
    form: &mut SetupNestingFormState,
    batch_action: &mut Option<PartPlacementBatchAction>,
) {
    let tok = ThemeTokens::from_ui(ui);

    // Mode selector row
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label("Mode:");
        for mode in [
            GuiPatternMode::Rectangular2D,
            GuiPatternMode::Polar2D,
            GuiPatternMode::Mirror,
        ] {
            ui.selectable_value(&mut form.pattern_mode, mode, mode.label());
        }
    });
    ui.add_space(4.0);

    let active_src_str = form
        .pattern_source_selector
        .clone()
        .unwrap_or_else(|| source_parts[0].0.to_selector_string());
    let active_src_label = source_parts
        .iter()
        .find(|(s, _)| s.to_selector_string() == active_src_str)
        .map_or(active_src_str.as_str(), |(_, lbl)| lbl.as_str());

    inspector_grid(ui, ("setup_pat_grid", setup_idx), |ui| {
        grid_row(
            ui,
            "Source Part",
            Some("Base part or solid body to duplicate into patterned instances"),
            |ui| {
                egui::ComboBox::from_id_salt(("setup_pat_source_cb", setup_idx))
                    .width(COMBO_COL_WIDTH)
                    .truncate()
                    .selected_text(active_src_label)
                    .show_ui(ui, |ui| {
                        for (sel, lbl) in source_parts {
                            let s_str = sel.to_selector_string();
                            let is_sel = form.pattern_source_selector.as_deref() == Some(&s_str);
                            if ui.selectable_label(is_sel, lbl).clicked() {
                                form.pattern_source_selector = Some(s_str);
                            }
                        }
                    });
            },
        );

        match form.pattern_mode {
            GuiPatternMode::Rectangular2D => {
                grid_row(
                    ui,
                    "Count X",
                    Some("Number of columns along +X (1..=32)"),
                    |ui| {
                        ui.push_id(("pat_rect_cx", setup_idx), |ui| {
                            ui.add_sized(
                                [INPUT_COL_WIDTH, ui.spacing().interact_size.y],
                                egui::DragValue::new(&mut form.rect_count_x)
                                    .range(1..=32)
                                    .speed(0.2),
                            );
                        });
                    },
                );
                grid_row(
                    ui,
                    "Count Y",
                    Some("Number of rows along +Y (1..=32)"),
                    |ui| {
                        ui.push_id(("pat_rect_cy", setup_idx), |ui| {
                            ui.add_sized(
                                [INPUT_COL_WIDTH, ui.spacing().interact_size.y],
                                egui::DragValue::new(&mut form.rect_count_y)
                                    .range(1..=32)
                                    .speed(0.2),
                            );
                        });
                    },
                );
                grid_row(
                    ui,
                    "Spacing X",
                    Some("Center-to-center pitch along +X"),
                    |ui| {
                        let _ = drag_length_mm(
                            ui,
                            ("pat_rect_sx", setup_idx),
                            &mut form.rect_spacing_x_mm,
                            display_unit,
                            0.0,
                            5000.0,
                            1.0,
                            INPUT_COL_WIDTH,
                        );
                    },
                );
                grid_row(
                    ui,
                    "Spacing Y",
                    Some("Center-to-center pitch along +Y"),
                    |ui| {
                        let _ = drag_length_mm(
                            ui,
                            ("pat_rect_sy", setup_idx),
                            &mut form.rect_spacing_y_mm,
                            display_unit,
                            0.0,
                            5000.0,
                            1.0,
                            INPUT_COL_WIDTH,
                        );
                    },
                );
                grid_row(
                    ui,
                    "Alternate Mirror",
                    Some("Mirror odd columns across local X for interlocked asymmetric parts"),
                    |ui| {
                        ui.checkbox(
                            &mut form.rect_alternating_mirror_x,
                            "Mirror Odd Columns (X)",
                        );
                    },
                );
            }
            GuiPatternMode::Polar2D => {
                grid_row(
                    ui,
                    "Count",
                    Some("Total instances around the circle (2..=64)"),
                    |ui| {
                        ui.push_id(("pat_polar_cnt", setup_idx), |ui| {
                            ui.add_sized(
                                [INPUT_COL_WIDTH, ui.spacing().interact_size.y],
                                egui::DragValue::new(&mut form.polar_count)
                                    .range(2..=64)
                                    .speed(0.2),
                            );
                        });
                    },
                );
                grid_row(
                    ui,
                    "Center X",
                    Some("Polar orbit center X coordinate"),
                    |ui| {
                        let _ = drag_length_mm(
                            ui,
                            ("pat_polar_cx", setup_idx),
                            &mut form.polar_center_x_mm,
                            display_unit,
                            -5000.0,
                            5000.0,
                            1.0,
                            INPUT_COL_WIDTH,
                        );
                    },
                );
                grid_row(
                    ui,
                    "Center Y",
                    Some("Polar orbit center Y coordinate"),
                    |ui| {
                        let _ = drag_length_mm(
                            ui,
                            ("pat_polar_cy", setup_idx),
                            &mut form.polar_center_y_mm,
                            display_unit,
                            -5000.0,
                            5000.0,
                            1.0,
                            INPUT_COL_WIDTH,
                        );
                    },
                );
                grid_row(
                    ui,
                    "Radius",
                    Some("Orbit radius (0 keeps source part's current radial distance)"),
                    |ui| {
                        let _ = drag_length_mm(
                            ui,
                            ("pat_polar_r", setup_idx),
                            &mut form.polar_radius_mm,
                            display_unit,
                            0.0,
                            5000.0,
                            1.0,
                            INPUT_COL_WIDTH,
                        );
                    },
                );
                grid_row(ui, "Start Angle", Some("Starting angle in degrees"), |ui| {
                    let _ = drag_angle_deg(
                        ui,
                        ("pat_polar_start", setup_idx),
                        &mut form.polar_start_angle_deg,
                        -360.0,
                        360.0,
                        1.0,
                        INPUT_COL_WIDTH,
                    );
                });
                grid_row(
                    ui,
                    "Sweep Angle",
                    Some("Total angular sweep in degrees (360 = full circle)"),
                    |ui| {
                        let _ = drag_angle_deg(
                            ui,
                            ("pat_polar_sweep", setup_idx),
                            &mut form.polar_sweep_deg,
                            -360.0,
                            360.0,
                            1.0,
                            INPUT_COL_WIDTH,
                        );
                    },
                );
                grid_row(
                    ui,
                    "Rotate",
                    Some("Rotate each derived instance around +Z to match its orbital angle"),
                    |ui| {
                        ui.checkbox(&mut form.polar_rotate_instances, "Rotate Around +Z");
                    },
                );
            }
            GuiPatternMode::Mirror => {
                grid_row(
                    ui,
                    "Axis",
                    Some("Mirror across X (YZ plane), Y (XZ plane), or both XY planes"),
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for axis in [GuiMirrorAxis::X, GuiMirrorAxis::Y, GuiMirrorAxis::XY] {
                                ui.selectable_value(&mut form.mirror_axis, axis, axis.label());
                            }
                        });
                    },
                );
                grid_row(
                    ui,
                    "Line Offset",
                    Some("World-space coordinate of the symmetry mirror plane"),
                    |ui| {
                        let _ = drag_length_mm(
                            ui,
                            ("pat_mirror_off", setup_idx),
                            &mut form.mirror_offset_mm,
                            display_unit,
                            -5000.0,
                            5000.0,
                            1.0,
                            INPUT_COL_WIDTH,
                        );
                    },
                );
                grid_row(
                    ui,
                    "Keep Source",
                    Some("Keep the original un-mirrored part included alongside mirrored copy"),
                    |ui| {
                        ui.checkbox(&mut form.mirror_keep_original, "Keep Original Part");
                    },
                );
            }
        }
    });

    ui.add_space(5.0);

    let has_patterns = !setup.part_patterns.is_empty()
        || setup.part_placements.iter().any(|p| p.pattern_id.is_some());

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if ui
            .button("Apply Pattern")
            .on_hover_text("Materialize pattern instances into Setup Part Placements (atomic Undo)")
            .clicked()
        {
            let source = source_parts
                .iter()
                .find(|(s, _)| s.to_selector_string() == active_src_str)
                .map(|(s, _)| s.clone())
                .unwrap_or_else(|| source_parts[0].0.clone());

            let req = match form.pattern_mode {
                GuiPatternMode::Rectangular2D => {
                    let pid = chip_project::next_pattern_id(setup, "rect");
                    GuiPatternApplyRequest::Single(PartPatternSpec::Rectangular2D {
                        pattern_id: pid,
                        source,
                        count_x: form.rect_count_x,
                        count_y: form.rect_count_y,
                        spacing_x_mm: form.rect_spacing_x_mm,
                        spacing_y_mm: form.rect_spacing_y_mm,
                        alternating_mirror_x: form.rect_alternating_mirror_x,
                    })
                }
                GuiPatternMode::Polar2D => {
                    let pid = chip_project::next_pattern_id(setup, "polar");
                    GuiPatternApplyRequest::Single(PartPatternSpec::Polar2D {
                        pattern_id: pid,
                        source,
                        count: form.polar_count,
                        center_xy_mm: [form.polar_center_x_mm, form.polar_center_y_mm],
                        radius_mm: form.polar_radius_mm,
                        start_angle_deg: form.polar_start_angle_deg,
                        sweep_deg: form.polar_sweep_deg,
                        rotate_instances: form.polar_rotate_instances,
                    })
                }
                GuiPatternMode::Mirror => match form.mirror_axis {
                    GuiMirrorAxis::X => {
                        let pid = chip_project::next_pattern_id(setup, "mirror");
                        GuiPatternApplyRequest::Single(PartPatternSpec::Mirror {
                            pattern_id: pid,
                            source,
                            plane: MirrorPlane::Yz,
                            offset_mm: form.mirror_offset_mm,
                            keep_original: form.mirror_keep_original,
                        })
                    }
                    GuiMirrorAxis::Y => {
                        let pid = chip_project::next_pattern_id(setup, "mirror");
                        GuiPatternApplyRequest::Single(PartPatternSpec::Mirror {
                            pattern_id: pid,
                            source,
                            plane: MirrorPlane::Xz,
                            offset_mm: form.mirror_offset_mm,
                            keep_original: form.mirror_keep_original,
                        })
                    }
                    GuiMirrorAxis::XY => GuiPatternApplyRequest::MirrorXY {
                        source,
                        offset_mm: form.mirror_offset_mm,
                        keep_original: form.mirror_keep_original,
                    },
                },
            };
            *batch_action = Some(PartPlacementBatchAction::ApplyPattern {
                request: req,
                undo_label: "Apply Part Pattern",
            });
        }

        if has_patterns
            && ui
                .button("Clear Pattern")
                .on_hover_text("Remove all pattern-derived instances while preserving base parts")
                .clicked()
        {
            *batch_action = Some(PartPlacementBatchAction::ClearPatterns {
                undo_label: "Clear Part Pattern",
            });
        }
    });

    if let Some(err) = &form.last_pattern_error {
        ui.add_space(4.0);
        inline_banner(ui, BannerKind::Error, err);
    }

    if !setup.part_patterns.is_empty() {
        let derived_count = setup
            .part_placements
            .iter()
            .filter(|p| p.pattern_id.is_some())
            .count();
        ui.add_space(4.0);
        ui.colored_label(
            tok.text_secondary,
            format!(
                "Active patterns: {} ({} derived instance(s))",
                setup.part_patterns.len(),
                derived_count
            ),
        );
    }
}

fn render_sheet_nesting_section(
    ui: &mut egui::Ui,
    setup: &Setup,
    setup_idx: usize,
    source_parts: &[(PartSelector, String)],
    display_unit: DisplayUnit,
    form: &mut SetupNestingFormState,
    batch_action: &mut Option<PartPlacementBatchAction>,
) {
    let tok = ThemeTokens::from_ui(ui);

    inspector_grid(ui, ("setup_nest_grid", setup_idx), |ui| {
        grid_row(ui, "Sheet Width", Some("Fixed 2D sheet X span"), |ui| {
            let _ = drag_length_mm(
                ui,
                ("nest_sheet_w", setup_idx),
                &mut form.sheet_width_mm,
                display_unit,
                1.0,
                10_000.0,
                2.0,
                INPUT_COL_WIDTH,
            );
        });
        grid_row(ui, "Sheet Height", Some("Fixed 2D sheet Y span"), |ui| {
            let _ = drag_length_mm(
                ui,
                ("nest_sheet_h", setup_idx),
                &mut form.sheet_height_mm,
                display_unit,
                1.0,
                10_000.0,
                2.0,
                INPUT_COL_WIDTH,
            );
        });
        grid_row(
            ui,
            "Border Margin",
            Some("Perimeter clamp/edge margin kept clear on all 4 sheet borders"),
            |ui| {
                let _ = drag_length_mm(
                    ui,
                    ("nest_margin", setup_idx),
                    &mut form.border_margin_mm,
                    display_unit,
                    0.0,
                    500.0,
                    0.5,
                    INPUT_COL_WIDTH,
                );
            },
        );
        grid_row(
            ui,
            "Min Spacing",
            Some("Minimum inter-part gap (effective gap = max(Min Spacing, Tool Diameter))"),
            |ui| {
                let _ = drag_length_mm(
                    ui,
                    ("nest_spacing", setup_idx),
                    &mut form.min_spacing_mm,
                    display_unit,
                    0.1,
                    500.0,
                    0.5,
                    INPUT_COL_WIDTH,
                );
            },
        );
        grid_row(
            ui,
            "Tool Diameter",
            Some("Optional cutter diameter kerf floor (0 = use Min Spacing only)"),
            |ui| {
                let _ = drag_length_mm(
                    ui,
                    ("nest_tool_d", setup_idx),
                    &mut form.tool_diameter_mm,
                    display_unit,
                    0.0,
                    200.0,
                    0.5,
                    INPUT_COL_WIDTH,
                );
            },
        );
        grid_row(
            ui,
            "Grain Direction",
            Some("Allowed Z-rotation rule for wood/composite grain alignment"),
            |ui| {
                egui::ComboBox::from_id_salt(("setup_nest_grain_cb", setup_idx))
                    .width(COMBO_COL_WIDTH)
                    .truncate()
                    .selected_text(form.grain_mode.label())
                    .show_ui(ui, |ui| {
                        for gm in GuiGrainMode::ALL {
                            ui.selectable_value(&mut form.grain_mode, gm, gm.label());
                        }
                    });
            },
        );
        if form.grain_mode == GuiGrainMode::FreeAngle {
            grid_row(
                ui,
                "Angle Step",
                Some("Incremental Z rotation step in degrees for Free Angle nesting"),
                |ui| {
                    let _ = drag_angle_deg(
                        ui,
                        ("nest_angle_step", setup_idx),
                        &mut form.grain_step_deg,
                        1.0,
                        180.0,
                        1.0,
                        INPUT_COL_WIDTH,
                    );
                },
            );
        }
        grid_row(
            ui,
            "Mirroring",
            Some("Allow nesting engine to flip asymmetric parts across X for denser packing"),
            |ui| {
                ui.checkbox(&mut form.allow_mirror, "Allow Mirror");
            },
        );
        grid_row(
            ui,
            "Stock Sync",
            Some("Resize Setup Stock to a FixedBox matching the nested sheet dimensions"),
            |ui| {
                ui.checkbox(&mut form.sync_stock, "Sync Stock to Sheet");
            },
        );
    });

    ui.add_space(5.0);
    ui.colored_label(tok.text_secondary, "Part Quantities");
    ui.add_space(2.0);
    inspector_grid(ui, ("setup_nest_qty_grid", setup_idx), |ui| {
        for (sel, lbl) in source_parts {
            let key = sel.to_selector_string();
            let qty = form.quantities.entry(key.clone()).or_insert(1);
            grid_row(
                ui,
                lbl,
                Some("Requested copy count on sheet (0 = skip part)"),
                |ui| {
                    ui.push_id(("setup_nest_qty", setup_idx, &key), |ui| {
                        ui.add_sized(
                            [64.0, ui.spacing().interact_size.y],
                            egui::DragValue::new(qty).range(0..=64).speed(0.2),
                        );
                    });
                },
            );
        }
    });

    ui.add_space(6.0);
    let has_nest = setup.sheet_nest.is_some()
        || setup
            .part_placements
            .iter()
            .any(|p| p.pattern_id.as_deref() == Some(chip_project::SHEET_NEST_PATTERN_ID));

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if ui
            .button("Nest Sheet")
            .on_hover_text("Run deterministic 2D true-shape sheet nesting (atomic Undo)")
            .clicked()
        {
            let quantities: Vec<SheetNestQuantity> = source_parts
                .iter()
                .filter_map(|(sel, _)| {
                    let key = sel.to_selector_string();
                    let q = form.quantities.get(&key).copied().unwrap_or(1);
                    (q > 0).then(|| SheetNestQuantity {
                        part: sel.clone(),
                        quantity: q,
                    })
                })
                .collect();
            let tool_diameter_mm = (form.tool_diameter_mm.is_finite()
                && form.tool_diameter_mm > 0.0)
                .then_some(form.tool_diameter_mm);
            let spec = SheetNestSpec {
                sheet_width_mm: form.sheet_width_mm,
                sheet_height_mm: form.sheet_height_mm,
                border_margin_mm: form.border_margin_mm,
                part_spacing_mm: form.min_spacing_mm,
                tool_diameter_mm,
                grain_rule: form.grain_mode.to_rule(form.grain_step_deg),
                allow_mirror: form.allow_mirror,
                sync_stock: form.sync_stock,
                quantities,
            };
            *batch_action = Some(PartPlacementBatchAction::NestSheet {
                spec,
                undo_label: "Nest Sheet Parts",
            });
        }

        if has_nest
            && ui
                .button("Clear Nest")
                .on_hover_text("Remove sheet-nested instances and clear sheet nesting spec")
                .clicked()
        {
            *batch_action = Some(PartPlacementBatchAction::ClearNest {
                undo_label: "Clear Sheet Nesting",
            });
        }
    });

    if let Some(err) = &form.last_nest_error {
        ui.add_space(4.0);
        inline_banner(ui, BannerKind::Error, err);
    }

    if let Some(report) = &form.last_nest_report {
        ui.add_space(6.0);
        render_nest_report_readout(ui, report, display_unit);
    }
}

fn render_nest_report_readout(
    ui: &mut egui::Ui,
    report: &SheetNestReport,
    display_unit: DisplayUnit,
) {
    let tok = ThemeTokens::from_ui(ui);
    let total_overflow: u32 = report
        .unplaced_overflow
        .iter()
        .map(|o| o.unplaced_count)
        .sum();
    let summary_text = format_nest_report_summary(report);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if total_overflow == 0 {
            badge_pill(ui, "All Placed", BadgeTone::Clean);
        } else {
            badge_pill(ui, &format!("Overflow: {total_overflow}"), BadgeTone::Warn);
        }
        ui.colored_label(tok.text_primary, summary_text);
    });

    ui.colored_label(
        tok.text_secondary,
        format!(
            "Shared-tab pairs: {} | Effective spacing: {}",
            report.shared_tab_pairs.len(),
            display_unit.format_length(report.effective_spacing_mm)
        ),
    );

    if !report.unplaced_overflow.is_empty() {
        ui.add_space(4.0);
        let details: Vec<String> = report
            .unplaced_overflow
            .iter()
            .map(|o| {
                format!(
                    "{} x{} ({})",
                    o.part.to_selector_string(),
                    o.unplaced_count,
                    o.reason
                )
            })
            .collect();
        inline_banner(
            ui,
            BannerKind::Warn,
            format!("Unplaced overflow: {}", details.join("; ")),
        );
    }
}
