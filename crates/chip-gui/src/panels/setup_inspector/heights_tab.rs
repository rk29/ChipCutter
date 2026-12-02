use chip_cam::{HeightReference, ResolvedSetup, Setup};
use chip_math::{DisplayUnit, EvalContext};

use crate::widgets::{BannerKind, InspectorForm, inline_banner, inspector_grid, section_card};

const SETUP_RETRACT_REFS: [HeightReference; 6] = [
    HeightReference::StockTop,
    HeightReference::StockBottom,
    HeightReference::ModelTop,
    HeightReference::ModelBottom,
    HeightReference::WcsOrigin,
    HeightReference::SetupClearance,
];

pub(super) struct HeightsTabCtx<'a> {
    pub(super) setup: &'a mut Setup,
    pub(super) setup_idx: usize,
    pub(super) eval_ctx: &'a EvalContext,
    pub(super) display_unit: DisplayUnit,
    pub(super) resolved: Option<Result<&'a ResolvedSetup, &'a str>>,
    pub(super) show_z_planes: &'a mut bool,
    pub(super) mutated_label: &'a mut Option<&'static str>,
}

pub(super) fn show_heights_tab(ui: &mut egui::Ui, ctx: HeightsTabCtx<'_>) {
    let HeightsTabCtx {
        setup,
        setup_idx,
        eval_ctx,
        display_unit,
        resolved,
        show_z_planes,
        mutated_label,
    } = ctx;

    section_card(
        ui,
        ("setup_safe_z_card", setup_idx),
        "Safe Z Clearance & Retract",
        true,
        |ui| {
            inspector_grid(ui, ("setup_heights_grid", setup_idx), |ui| {
                let mut f = InspectorForm::new(ui, ("setup_heights_form", setup_idx), eval_ctx);
                f.set_tip("Overlay translucent Clearance and Retract Z planes inside the 3D viewport")
                    .row("3D Z Planes", |ui| {
                        ui.checkbox(show_z_planes, "Preview in viewport")
                            .on_hover_text("Overlay translucent Clearance and Retract Z planes inside the 3D viewport");
                    });

                f.set_tip("Reference datum plane for Setup Z clearance rapid moves")
                    .combo(
                        "Clearance Datum",
                        &mut setup.heights.clearance.reference,
                        &HeightReference::SETUP_REFS,
                        HeightReference::label,
                        "Change Setup Clearance Reference",
                    );
                f.set_tip("Signed Z offset added to Clearance datum plane")
                    .len(
                        "Clearance Offset",
                        &mut setup.heights.clearance.offset,
                        "Edit Setup Clearance Offset",
                    );
                f.set_tip("Reference datum plane for Setup Z retract moves")
                    .combo(
                        "Retract Datum",
                        &mut setup.heights.retract.reference,
                        &SETUP_RETRACT_REFS,
                        HeightReference::label,
                        "Change Setup Retract Reference",
                    );
                f.set_tip("Signed Z offset added to Retract datum plane")
                    .len(
                        "Retract Offset",
                        &mut setup.heights.retract.offset,
                        "Edit Setup Retract Offset",
                    );
                if let Some(lbl) = f.take_undo_label() {
                    *mutated_label = Some(lbl);
                }
            });

            if let Some(Ok(rs)) = resolved {
                let fmt = |v| display_unit.format_length(v);
                ui.add_space(5.0);
                inline_banner(
                    ui,
                    BannerKind::Info,
                    format!(
                        "Clearance Z: {}  ·  Retract Z: {}\nStock Top: {}  ·  Model Top: {}  ·  Stock Bot: {}",
                        fmt(rs.clearance_z_wcs),
                        fmt(rs.retract_z_wcs),
                        fmt(rs.stock.aabb_wcs().max.z),
                        fmt(rs.model_aabb_wcs.max.z),
                        fmt(rs.stock.aabb_wcs().min.z),
                    ),
                );
            }
        },
    );
}
