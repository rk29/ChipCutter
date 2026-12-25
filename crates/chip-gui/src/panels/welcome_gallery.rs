//! Welcome / Quick-Start Overlay & Filterable Sample Projects Gallery (`08-ui-viewport.md`).

use std::path::{Path, PathBuf};

use egui::{CornerRadius, Margin, Sense, Stroke, StrokeKind};

use crate::{
    panels::sample_thumbs::{SAMPLE_THUMB_ASPECT_H_OVER_W, SampleThumbCache},
    prefs::UserPreferences,
    theme::ThemeTokens,
    widgets::{
        BadgeTone, IconKind, ModalShell, badge_pill, icon_button, inline_icon, modal_body_height,
        modal_footer, paint_icon, primary_icon_button, search_input, static_card,
    },
};

/// Stable `egui::Id` salt used by the Sample Projects Gallery modal window.
pub const SAMPLE_GALLERY_WINDOW_ID: &str = "chipcutter_sample_gallery_modal";

/// Maximum newly-visible thumbnails decoded per frame to avoid UI hitching while scrolling.
const MAX_THUMBS_DECODED_PER_FRAME: usize = 12;

pub use chip_demos::{GALLERY_CATALOG as SAMPLE_CATALOG, SampleCategory, SampleId, SampleSpec};

/// Returns the GUI [`IconKind`] representing a built-in [`SampleId`] in the Welcome Gallery.
const fn sample_icon(id: SampleId) -> IconKind {
    match id {
        SampleId::AdaptiveRestDemo
        | SampleId::FeedOptPocket
        | SampleId::VerticalWallBarRounding => IconKind::Adaptive2D,
        SampleId::VCarveSignAndInlay | SampleId::RotaryWrappedEngraving => IconKind::VCarve,
        SampleId::EngravedNameplate => IconKind::Sketch2D,
        SampleId::Pure2dRouterPanel | SampleId::SvgBadgeSign => IconKind::VectorImport,
        SampleId::MultiFeatureBracket
        | SampleId::ReachMeasureBosses
        | SampleId::StlPrismatic25d => IconKind::Pocket2D,
        SampleId::MultiFeatureBracketTilted
        | SampleId::RotaryIndexedShaft
        | SampleId::RotaryHelicalFlute
        | SampleId::TwoSidedViseWorkholding
        | SampleId::FlipJigSoftJaws
        | SampleId::KeepOutClamps
        | SampleId::IndexedModelBounds
        | SampleId::FixturePlateDowelFlip
        | SampleId::RotaryCrankshaftFixture
        | SampleId::RotaryBAxisFixture
        | SampleId::TripleHelixOverhang => IconKind::OrthoCube,
        SampleId::RevisionDemoV1 | SampleId::TutorialReloadV2 => IconKind::Reload,
        SampleId::ReliefWaveMesh => IconKind::Facing,
        SampleId::ThreadMillManifold => IconKind::ThreadMill,
        SampleId::UndercutAndDeburrBlock | SampleId::DovetailRailKeyway => IconKind::Dovetail,
        SampleId::CurvedDeburr3D => IconKind::Deburr3D,
        SampleId::Aluminum6063DeepBore => IconKind::DrillBore,
        _ => IconKind::StepModel,
    }
}

/// Stable `egui::Id` salt for the embedded main-window Welcome View container.
pub const WELCOME_VIEW_ID: &str = "chipcutter_welcome_view";

/// High-level action emitted by either the embedded Welcome View or the Sample Projects Gallery.
#[derive(Debug, Clone)]
pub enum WelcomeGalleryAction {
    NewProject,
    OpenProjectDialog,
    OpenGCodeBackplot,
    ImportStepDialog,
    ImportMeshDialog,
    ImportVectorDialog,
    StartPure2dSketchJob,
    OpenSampleGallery,
    LoadSample(SampleId),
    OpenRecentPath(PathBuf),
    ClearRecentFiles,
}

#[derive(Debug, Default)]
pub struct SampleGalleryModalState {
    pub open: bool,
    pub category: SampleCategory,
    pub search_query: String,
    pub thumbs: SampleThumbCache,
}

/// Renders the embedded **Welcome View** directly inside the main window's central panel
/// whenever zero project tabs are open (`tabs.is_empty()`).
pub fn show_welcome_view(
    ui: &mut egui::Ui,
    prefs: &mut UserPreferences,
) -> Option<WelcomeGalleryAction> {
    let mut action = None;
    let tok = ThemeTokens::for_theme(prefs.theme);

    let avail_w = ui.available_width().max(320.0);
    let content_w = (avail_w - 48.0).clamp(320.0, 860.0);
    let side_pad = ((avail_w - content_w) * 0.5).max(16.0);

    egui::ScrollArea::vertical()
        .id_salt(WELCOME_VIEW_ID)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(18.0);
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(side_pad.round() as i8, 0))
                .show(ui, |ui| {
                    ui.set_width(content_w);
                    ui.vertical(|ui| {
                        // Header row
                        ui.horizontal(|ui| {
                            inline_icon(ui, IconKind::Sparkles, tok.accent, 18.0);
                            ui.heading("Welcome to ChipCutter");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    badge_pill(
                                        ui,
                                        &format!("v{}", crate::panels::about::APP_VERSION),
                                        BadgeTone::Accent,
                                    );
                                },
                            );
                        });
                        ui.label(
                            egui::RichText::new(
                                "2.5D Milling, Routing, & 3D V-Carve CAM - Offline STEP, DXF/SVG, Parametric Sketches, Stock Sim & Post",
                            )
                            .color(tok.text_muted),
                        );
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(10.0);

                        // Responsive two-column content with fixed computed column widths
                        // (no available_width() feedback loop).
                        let col_gap = 12.0_f32;
                        let col_w = ((content_w - col_gap) * 0.5).floor().max(240.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;

                            // Left column: Start / Open actions
                            ui.allocate_ui_with_layout(
                                egui::vec2(col_w, 0.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_width(col_w);
                                    static_card(ui, Some("Start or Open a Job"), |ui| {
                                        ui.spacing_mut().item_spacing.y = 6.0;
                                        if welcome_action_row(
                                            ui,
                                            IconKind::Plus,
                                            "New Blank Project",
                                            "Create a fresh CAM project tab with your default machine settings (Ctrl+T)",
                                        ) {
                                            action = Some(WelcomeGalleryAction::NewProject);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::FolderOpen,
                                            "Open Project or Portable Bundle...",
                                            "Load an existing .chip.toml manifest or self-contained .chipz archive (Ctrl+O)",
                                        ) {
                                            action = Some(WelcomeGalleryAction::OpenProjectDialog);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::StepModel,
                                            "Import 3D STEP Solid...",
                                            "Load an ISO 10303-21 (.step / .stp) CAD part and initialize Stock & G54 WCS",
                                        ) {
                                            action = Some(WelcomeGalleryAction::ImportStepDialog);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::StepModel,
                                            "Import 3D Mesh (STL / OBJ / 3MF)...",
                                            "Preview physical size & units on sculpted .stl, .obj, or .3mf triangle meshes",
                                        ) {
                                            action = Some(WelcomeGalleryAction::ImportMeshDialog);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::VectorImport,
                                            "Import 2D DXF / SVG Artwork...",
                                            "Preview physical scale, heal micro-gaps, and create a Pure-2D router/laser/engraving job",
                                        ) {
                                            action = Some(WelcomeGalleryAction::ImportVectorDialog);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::Sketch2D,
                                            "New Pure-2D Parametric Sketch",
                                            "Start on blank sheet stock with interactive Rectangles, Slots, Bolt Circles & CAM Text",
                                        ) {
                                            action = Some(WelcomeGalleryAction::StartPure2dSketchJob);
                                        }
                                        if welcome_action_row(
                                            ui,
                                            IconKind::Play,
                                            "Backplot / Verify G-Code...",
                                            "Open an external .nc/.ngc/.tap/.gcode file in isolated Tri-Dexel crash & gouge backplot mode",
                                        ) {
                                            action = Some(WelcomeGalleryAction::OpenGCodeBackplot);
                                        }
                                        let sample_count_subtitle = format!(
                                            "Explore {} ready-to-machine 3D STEP, Undercut, Mesh, 4th-Axis, Thread Mill, Pure-2D, and V-Inlay demos",
                                            SAMPLE_CATALOG.len()
                                        );
                                        if welcome_action_row(
                                            ui,
                                            IconKind::Sparkles,
                                            "Browse Sample Projects Gallery...",
                                            &sample_count_subtitle,
                                        ) {
                                            action = Some(WelcomeGalleryAction::OpenSampleGallery);
                                        }
                                    });
                                },
                            );

                            // Right column: Recent Projects + Featured Samples
                            ui.allocate_ui_with_layout(
                                egui::vec2(col_w, 0.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_width(col_w);
                                    static_card(ui, Some("Recent Projects"), |ui| {
                                        if prefs.recent_files.is_empty() {
                                            ui.weak("No recent projects opened yet.");
                                        } else {
                                            let mut clicked_recent: Option<PathBuf> = None;
                                            egui::ScrollArea::vertical()
                                                .id_salt("welcome_recent_scroll")
                                                .max_height(180.0)
                                                .show(ui, |ui| {
                                                    for p in &prefs.recent_files {
                                                        let exists = p.exists();
                                                        let fname = p
                                                            .file_name()
                                                            .and_then(|s| s.to_str())
                                                            .unwrap_or("project");
                                                        let parent_disp = p
                                                            .parent()
                                                            .map(Path::to_string_lossy)
                                                            .unwrap_or_default();
                                                        ui.horizontal(|ui| {
                                                            let resp = ui
                                                                .add_enabled(
                                                                    exists,
                                                                    egui::Button::selectable(
                                                                        false, fname,
                                                                    )
                                                                    .truncate(),
                                                                )
                                                                .on_hover_text(format!(
                                                                    "{}{}",
                                                                    p.display(),
                                                                    if exists {
                                                                        ""
                                                                    } else {
                                                                        " (missing on disk)"
                                                                    }
                                                                ));
                                                            if resp.clicked() {
                                                                clicked_recent = Some(p.clone());
                                                            }
                                                            if !exists {
                                                                ui.colored_label(
                                                                    tok.warn_fg,
                                                                    "(missing)",
                                                                );
                                                            } else {
                                                                ui.weak(truncate_left(
                                                                    &parent_disp,
                                                                    26,
                                                                ));
                                                            }
                                                        });
                                                    }
                                                });
                                            if let Some(p) = clicked_recent {
                                                action = Some(
                                                    WelcomeGalleryAction::OpenRecentPath(p),
                                                );
                                            }
                                            if ui
                                                .small_button("Clear Recent List")
                                                .on_hover_text(
                                                    "Clear all entries from the recent projects list",
                                                )
                                                .clicked()
                                            {
                                                action =
                                                    Some(WelcomeGalleryAction::ClearRecentFiles);
                                            }
                                        }
                                    });

                                    static_card(ui, Some("Quick-Launch Featured Demos"), |ui| {
                                        ui.spacing_mut().item_spacing.y = 5.0;
                                        for (id, icon, lbl) in [
                                            (
                                                SampleId::CamTortureBlock,
                                                IconKind::StepModel,
                                                "CAM Torture Block (3D STEP - 8 Ops)",
                                            ),
                                            (
                                                SampleId::AdaptiveRestDemo,
                                                IconKind::Adaptive2D,
                                                "2D Adaptive Roughing + Rest Machining",
                                            ),
                                            (
                                                SampleId::VCarveSignAndInlay,
                                                IconKind::VCarve,
                                                "V-Carve Sign & Mated Male V-Inlay",
                                            ),
                                        ] {
                                            if icon_button(
                                                ui,
                                                icon,
                                                Some(lbl),
                                                "Load ready-to-simulate sample job in a new tab",
                                            )
                                            .clicked()
                                            {
                                                action = Some(WelcomeGalleryAction::LoadSample(id));
                                            }
                                        }
                                    });
                                },
                            );
                        });

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.weak(
                            "Tip: Ctrl+T New Tab | Ctrl+O Open Project | Ctrl+K Command Palette | F1 Shortcuts",
                        );
                        ui.add_space(16.0);
                    });
                });
        });

    action
}

/// Renders the filterable **Sample Projects Gallery** modal.
pub fn show_sample_gallery_modal(
    ctx: &egui::Context,
    state: &mut SampleGalleryModalState,
) -> Option<SampleId> {
    if !state.open {
        return None;
    }

    let mut picked: Option<SampleId> = None;
    let mut keep_open = state.open;
    let mut close_clicked = false;
    let match_count = std::cell::Cell::new(0usize);

    let mut decode_budget = MAX_THUMBS_DECODED_PER_FRAME;

    let _ = ModalShell::new(SAMPLE_GALLERY_WINDOW_ID, "Sample Projects Gallery")
        .default_size([880.0, 620.0])
        .min_size([680.0, 480.0])
        .resizable(true)
        .show(
            ctx,
            &mut keep_open,
            |ui| {
                let tok = ThemeTokens::from_ui(ui);
                let body_w = ui.available_width().max(640.0);
                ui.set_min_width(body_w);

                ui.horizontal_wrapped(|ui| {
                    for cat in SampleCategory::ALL {
                        ui.selectable_value(&mut state.category, cat, cat.label())
                            .on_hover_text(format!(
                                "Filter sample projects by category: {}",
                                cat.label()
                            ));
                    }
                    ui.separator();
                    search_input(ui, &mut state.search_query, "Filter samples...", 180.0);
                });
                ui.separator();

                let q = state.search_query.trim().to_ascii_lowercase();
                let filtered: Vec<&SampleSpec> = SAMPLE_CATALOG
                    .iter()
                    .copied()
                    .filter(|s| {
                        let Some(meta) = s.gallery_meta() else {
                            return false;
                        };
                        (state.category == SampleCategory::All || meta.category == state.category)
                            && (q.is_empty()
                                || meta.title.to_ascii_lowercase().contains(&q)
                                || meta.summary.to_ascii_lowercase().contains(&q)
                                || meta.badge.to_ascii_lowercase().contains(&q)
                                || s.canonical_slug.contains(&q)
                                || s.gallery_slug().contains(&q)
                                || s.aliases.iter().any(|a| a.contains(&q)))
                    })
                    .collect();
                match_count.set(filtered.len());

                let scroll_h = modal_body_height(ui, 300.0);
                egui::ScrollArea::vertical()
                    .id_salt("sample_gallery_scroll")
                    .auto_shrink([false, false])
                    .min_scrolled_height(scroll_h)
                    .max_height(scroll_h)
                    .show(ui, |ui| {
                        let inner_w = ui.available_width().max(600.0);
                        ui.set_min_width(inner_w);
                        if filtered.is_empty() {
                            ui.add_space(48.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "No sample projects match the current filter.",
                                    )
                                    .color(tok.text_muted),
                                );
                                ui.add_space(8.0);
                                if ui
                                    .button("Clear Filter")
                                    .on_hover_text(
                                        "Reset category selection and search query to show all samples",
                                    )
                                    .clicked()
                                {
                                    state.category = SampleCategory::All;
                                    state.search_query.clear();
                                }
                            });
                            return;
                        }
                        let col_count = if inner_w >= 860.0 { 3 } else { 2 };
                        let col_gap = ui.spacing().item_spacing.x;
                        let col_w = ((inner_w - col_gap * (col_count as f32 - 1.0))
                            / col_count as f32)
                            .floor()
                            .max(240.0);
                        let thumb_w = (col_w - 20.0).max(160.0);
                        let thumb_h = (thumb_w * SAMPLE_THUMB_ASPECT_H_OVER_W).round().max(98.0);

                        let thumb_size = egui::vec2(thumb_w, thumb_h);

                        for row in filtered.chunks(col_count) {
                            ui.columns(col_count, |cols| {
                                for (col_idx, spec) in row.iter().enumerate() {
                                    let card_clicked = render_sample_gallery_card(
                                        &mut cols[col_idx],
                                        ctx,
                                        &tok,
                                        spec,
                                        thumb_size,
                                        &mut state.thumbs,
                                        &mut decode_budget,
                                    );
                                    if let Some(id) = card_clicked {
                                        picked = Some(id);
                                    }
                                }
                            });
                            ui.add_space(8.0);
                        }
                    });
            },
            |ui| {
                modal_footer(
                    ui,
                    |ui| {
                        ui.weak(format!(
                            "Showing {} of {} sample projects",
                            match_count.get(),
                            SAMPLE_CATALOG.len()
                        ));
                    },
                    |ui| {
                        if ui
                            .button("Close")
                            .on_hover_text("Close Sample Projects Gallery")
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    },
                );
            },
        );

    if picked.is_some() || close_clicked {
        keep_open = false;
    }
    state.open = keep_open;
    picked
}

fn render_sample_gallery_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    tok: &ThemeTokens,
    spec: &SampleSpec,
    thumb_size: egui::Vec2,
    thumbs: &mut SampleThumbCache,
    decode_budget: &mut usize,
) -> Option<SampleId> {
    let meta = spec.gallery_meta()?;
    let icon = sample_icon(spec.id);
    let mut picked = None;
    let thumb_w = thumb_size.x;
    let card_hover_id = ui.scope_id().with(("sample_card_hover", spec.id));
    let was_hovered = ui.data(|d| d.get_temp::<bool>(card_hover_id).unwrap_or(false));
    let card_stroke = if was_hovered {
        Stroke::new(1.25, tok.accent)
    } else {
        Stroke::new(1.0, tok.border)
    };

    let frame_resp = egui::Frame::NONE
        .fill(tok.card_bg)
        .stroke(card_stroke)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(9, 8))
        .show(ui, |ui| {
            ui.set_min_width(thumb_w);
            ui.set_max_width(thumb_w);

            // 1. Fixed-aspect (320:198) thumbnail slot with lazy per-card texture decode
            let (thumb_rect, thumb_resp) = ui.allocate_exact_size(thumb_size, Sense::click());
            let thumb_visible = ui.is_rect_visible(thumb_rect);
            if thumb_visible {
                let thumb_radius = CornerRadius::same(4);
                let painter = ui.painter();
                painter.rect_filled(thumb_rect, thumb_radius, tok.panel_bg);

                if let Some(tex) = thumbs.texture_for(ctx, spec.id, decode_budget) {
                    egui::Image::from_texture((tex.id(), thumb_rect.size()))
                        .corner_radius(thumb_radius)
                        .paint_at(ui, thumb_rect);
                } else {
                    let icon_rect =
                        egui::Rect::from_center_size(thumb_rect.center(), egui::vec2(28.0, 28.0));
                    paint_icon(painter, icon_rect, icon, tok.text_muted);
                }

                let thumb_border = if thumb_resp.hovered() {
                    Stroke::new(1.5, tok.accent)
                } else {
                    Stroke::new(1.0, tok.border)
                };
                painter.rect_stroke(thumb_rect, thumb_radius, thumb_border, StrokeKind::Inside);

                // Subtle top-right category pill over thumbnail corner
                let tag_text = meta.category.short_tag();
                let galley = painter.layout_no_wrap(
                    tag_text.to_owned(),
                    egui::FontId::proportional(10.0),
                    tok.text_primary,
                );
                let pill_size = egui::vec2(galley.size().x + 10.0, 16.0);
                let pill_rect = egui::Rect::from_min_size(
                    egui::pos2(
                        thumb_rect.right() - pill_size.x - 5.0,
                        thumb_rect.top() + 5.0,
                    ),
                    pill_size,
                );
                painter.rect(
                    pill_rect,
                    CornerRadius::same(4),
                    tok.hud_bg,
                    Stroke::new(1.0, tok.hud_border),
                    StrokeKind::Inside,
                );
                painter.galley(
                    egui::pos2(
                        pill_rect.center().x - galley.size().x * 0.5,
                        pill_rect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    tok.text_primary,
                );
            }

            let thumb_resp = thumb_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("Click to open '{}'", meta.title));
            if thumb_resp.clicked() {
                picked = Some(spec.id);
            }

            ui.add_space(6.0);

            // 2. Single-line truncated title with icon
            ui.horizontal(|ui| {
                inline_icon(ui, icon, tok.accent, 14.0);
                ui.add(egui::Label::new(egui::RichText::new(meta.title).strong()).truncate())
                    .on_hover_text(meta.title);
            });

            ui.add_space(3.0);

            // 3. Technical metadata badge
            badge_pill(ui, meta.badge, BadgeTone::Info);

            ui.add_space(4.0);

            // 4. Bounded uniform-height summary box (clipped so all row cards align evenly)
            let summary_h = 44.0_f32;
            let (summary_rect, summary_resp) =
                ui.allocate_exact_size(egui::vec2(thumb_w, summary_h), Sense::hover());
            if ui.is_rect_visible(summary_rect) {
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(summary_rect)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                child.set_clip_rect(summary_rect.intersect(ui.clip_rect()));
                child.add(
                    egui::Label::new(
                        egui::RichText::new(meta.summary)
                            .small()
                            .color(tok.text_secondary),
                    )
                    .wrap(),
                );
            }
            summary_resp.on_hover_text(meta.summary);

            ui.add_space(6.0);

            // 5. Action footer row
            ui.horizontal(|ui| {
                if primary_icon_button(
                    ui,
                    IconKind::FolderOpen,
                    "Open Sample",
                    "Load this sample job into the workspace",
                )
                .clicked()
                {
                    picked = Some(spec.id);
                }
                if spec.id == SampleId::RevisionDemoV1
                    && ui
                        .button("Reload Rev v2")
                        .on_hover_text(
                            "Associatively reload CAD Revision v2 onto the active v1 project",
                        )
                        .clicked()
                {
                    picked = Some(SampleId::TutorialReloadV2);
                }
            });
        });

    let hovered_now =
        frame_resp.response.hovered() || ui.rect_contains_pointer(frame_resp.response.rect);
    ui.data_mut(|d| d.insert_temp(card_hover_id, hovered_now));

    picked
}

fn welcome_action_row(ui: &mut egui::Ui, icon: IconKind, title: &str, subtitle: &str) -> bool {
    let tok = ThemeTokens::from_ui(ui);
    let mut clicked = false;
    egui::Frame::NONE
        .fill(tok.elevated_bg)
        .stroke(Stroke::new(1.0, tok.border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                inline_icon(ui, icon, tok.accent, 15.0);
                if ui.link(egui::RichText::new(title).strong()).clicked() {
                    clicked = true;
                }
            });
            ui.small(subtitle);
        });
    clicked
}

fn truncate_left(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let tail: String = s.chars().skip(count - max_chars).collect();
        format!("...{tail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_sample_cli_slugs_and_canonical_catalog_parity() {
        use chip_demos::SampleCatalog;

        for spec in SAMPLE_CATALOG {
            assert_eq!(
                SampleCatalog::find_by_slug(spec.id.canonical_slug()),
                Some(spec.id),
                "canonical slug '{}' did not resolve to {:?}",
                spec.id.canonical_slug(),
                spec.id
            );
            assert_eq!(
                SampleCatalog::find_by_slug(spec.id.gallery_slug()),
                Some(spec.id),
                "gallery slug '{}' did not resolve to {:?}",
                spec.id.gallery_slug(),
                spec.id
            );
            assert_eq!(
                SampleId::from_cli_slug(spec.id.cli_slug()),
                Ok(spec.id),
                "from_cli_slug('{}') did not roundtrip to {:?}",
                spec.id.cli_slug(),
                spec.id
            );
            for alias in spec.aliases {
                assert_eq!(
                    SampleCatalog::find_by_slug(alias),
                    Some(spec.id),
                    "alias '{alias}' did not resolve to {:?}",
                    spec.id
                );
            }
        }

        // Legacy and canonical slugs resolve identically with zero drift
        assert_eq!(
            SampleId::from_cli_slug("sample-plate"),
            Ok(SampleId::MachinedPlate)
        );
        assert_eq!(
            SampleId::from_cli_slug("machined-plate"),
            Ok(SampleId::MachinedPlate)
        );
        assert_eq!(
            SampleId::from_cli_slug("multi-feature"),
            Ok(SampleId::MultiFeatureBracket)
        );
        assert_eq!(
            SampleId::from_cli_slug("multi-feature-bracket"),
            Ok(SampleId::MultiFeatureBracket)
        );
        assert_eq!(
            SampleId::from_cli_slug("tilted-bracket"),
            Ok(SampleId::MultiFeatureBracketTilted)
        );
        assert_eq!(
            SampleId::from_cli_slug("multi-feature-bracket-tilted"),
            Ok(SampleId::MultiFeatureBracketTilted)
        );
        assert_eq!(
            SampleId::from_cli_slug("revision-v2"),
            Ok(SampleId::TutorialReloadV2)
        );
        assert_eq!(
            SampleId::from_cli_slug("14-reload-v2"),
            Ok(SampleId::TutorialReloadV2)
        );
        assert_eq!(SAMPLE_CATALOG.len(), 39);
        assert!(SampleId::from_cli_slug("nonexistent").is_err());
    }

    #[test]
    fn sample_gallery_modal_size_is_stable_across_category_and_search_filters() {
        use crate::theme::{AppTheme, apply_theme};

        let steps: &[(SampleCategory, &str)] = &[
            (SampleCategory::All, ""),
            (SampleCategory::All, ""),
            (SampleCategory::All, ""),
            (SampleCategory::Step3D, ""),
            (SampleCategory::Mesh3D, ""),
            (SampleCategory::Pure2dSketch, ""),
            (SampleCategory::VCarveTypography, ""),
            (SampleCategory::All, "rotary"),
            (SampleCategory::All, "crankshaft"),
            (SampleCategory::All, "zzzz_no_match"),
            (SampleCategory::All, "zzzz_no_match"),
            (SampleCategory::All, ""),
            (SampleCategory::All, ""),
        ];

        for theme in [AppTheme::Dark, AppTheme::Light] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut state = SampleGalleryModalState {
                open: true,
                category: SampleCategory::All,
                search_query: String::new(),
                thumbs: SampleThumbCache::default(),
            };
            let win_id = egui::Id::unique(SAMPLE_GALLERY_WINDOW_ID);
            let mut rects = Vec::with_capacity(steps.len());

            for (frame, &(cat, query)) in steps.iter().enumerate() {
                state.category = cat;
                state.search_query = query.to_string();
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::Vec2::new(1280.0, 900.0),
                        )),
                        time: Some(frame as f64 * 0.016),
                        ..Default::default()
                    },
                    |ui| {
                        let _ = show_sample_gallery_modal(ui.ctx(), &mut state);
                    },
                );
                out.textures_delta.clear();
                let rect = ctx
                    .memory(|m| m.area_rect(win_id))
                    .unwrap_or_else(|| panic!("gallery modal rect missing on frame {}", frame + 1));
                rects.push(rect);
            }

            // After initial 2-frame settlement, outer modal width & height must vary by <= 1.0 px
            // across all category pills, partial queries, 1-match, 0-match empty state, and reset!
            let base = rects[2];
            for (idx, r) in rects.iter().enumerate().skip(3) {
                let dw = (r.width() - base.width()).abs();
                let dh = (r.height() - base.height()).abs();
                assert!(
                    dw <= 1.0 && dh <= 1.0,
                    "theme={theme:?} step={} ({:?}): modal drifted by dw={dw:.2}, dh={dh:.2} ({:.1}x{:.1} vs settled {:.1}x{:.1})",
                    idx,
                    steps[idx],
                    r.width(),
                    r.height(),
                    base.width(),
                    base.height()
                );
            }
        }
    }
}
