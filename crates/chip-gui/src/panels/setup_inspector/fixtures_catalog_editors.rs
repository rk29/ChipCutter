//! Quick-add toolbar helpers and aligned two-column `InspectorForm` editors for catalog
//! workholding fixtures:
//! - Vise presets (`Generic` + `Inception Machines Low Profile Vise` with reversible 3 mm step jaws)
//! - Parametric V-Block (`VBlockSpec`) with analytic seating readout
//! - Matched Machinist Parallels (`ParallelsSpec`) with elevation & clear channel readout
//! - 1-2-3 Setup Blocks (`SetupBlock123Spec`) with imperial/metric standard and 3 face-up orientations

use chip_cam::{
    Block123Layout, Block123Orientation, Block123Standard, FixtureBody, FixtureKind, FixtureZRef,
    InceptionJawMode, ParallelsPreset, ParallelsSpec, ResolvedSetup, Setup, SetupBlock123Spec,
    VBlockAxis, VBlockSeatMode, VBlockSpec, VBlockStockProfile, ViseClampAxis, VisePreset,
};
use chip_math::DisplayUnit;
use chip_project::ProjectCommand;

use crate::{
    theme::ThemeTokens,
    widgets::{
        BannerKind, INPUT_COL_WIDTH, InspectorForm, drag_angle_deg_with_step90, inline_banner,
        static_card,
    },
};

/// Renders the `+ Vise` dropdown menu offering Standard 4" Machinist Vise and Inception Machines
/// Low Profile Vise presets (Serrated and 3 mm Step Smooth jaws).
pub(super) fn show_add_vise_menu(
    ui: &mut egui::Ui,
    setup: &Setup,
    setup_idx: usize,
    pending_cmds: &mut Vec<ProjectCommand>,
) {
    ui.menu_button("+ Vise", |ui| {
        let presets: [(&str, &str, VisePreset, InceptionJawMode); 3] = [
            (
                "Standard 4\" Machinist Vise",
                "Add a standard 100 mm (4 in) two-jaw machinist vise with parallels",
                VisePreset::Generic,
                InceptionJawMode::Serrated,
            ),
            (
                "Inception Low Profile Vise (Serrated Jaws)",
                "Add an Inception Machines Low Profile Vise (210 x 75 x 35 mm, 128 mm max opening, serrated 6 mm grip jaws)",
                VisePreset::InceptionLowProfile,
                InceptionJawMode::Serrated,
            ),
            (
                "Inception Low Profile Vise (3 mm Step Smooth Jaws)",
                "Add an Inception Machines Low Profile Vise with reversed 3 mm smooth step jaws",
                VisePreset::InceptionLowProfile,
                InceptionJawMode::StepSmooth3mm,
            ),
        ];
        for (label, tip, preset, jaw_mode) in presets {
            if ui.button(label).on_hover_text(tip).clicked() {
                let n = setup
                    .fixtures
                    .iter()
                    .filter(|f| matches!(f.kind, FixtureKind::ViseJaws { .. }))
                    .count()
                    + 1;
                let name = if n == 1 {
                    preset.short_name().to_string()
                } else {
                    format!("{} {n}", preset.short_name())
                };
                let body = FixtureBody::default_vise_preset(String::new(), name, preset, jaw_mode);
                pending_cmds.push(ProjectCommand::AddFixture {
                    setup_idx,
                    fixture: Box::new(body),
                    register_fixture_model: None,
                    undo_label: Some("Add Vise Fixture".to_string()),
                });
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(
        "Add a Standard 4\" Machinist Vise or Inception Machines Low Profile Vise preset to this Setup",
    );
}

/// Renders `+ V-Block`, `+ Parallels`, and `+ 1-2-3 Block` quick-add toolbar controls.
pub(super) fn show_add_catalog_fixture_buttons(
    ui: &mut egui::Ui,
    setup: &Setup,
    setup_idx: usize,
    pending_cmds: &mut Vec<ProjectCommand>,
) {
    if ui
        .small_button("+ V-Block")
        .on_hover_text(
            "Add a parametric 90 deg precision V-block cradle for round or square-diamond bar stock with optional bridge clamp",
        )
        .clicked()
    {
        let n = setup
            .fixtures
            .iter()
            .filter(|f| matches!(f.kind, FixtureKind::VBlock(_)))
            .count()
            + 1;
        let name = if n == 1 {
            "Precision V-Block".to_string()
        } else {
            format!("Precision V-Block {n}")
        };
        let mut body = FixtureBody::default_vblock(String::new(), name);
        body.kind = FixtureKind::VBlock(Box::default());
        pending_cmds.push(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: Some("Add V-Block Fixture".to_string()),
        });
    }

    if ui
        .small_button("+ Parallels")
        .on_hover_text(
            "Add a matched pair of machinist parallels elevating stock with an open central through-cut channel",
        )
        .clicked()
    {
        let spec = ParallelsSpec::default();
        let n = setup
            .fixtures
            .iter()
            .filter(|f| matches!(f.kind, FixtureKind::ParallelsPair(_)))
            .count()
            + 1;
        let name = if n == 1 {
            spec.preset.short_name().to_string()
        } else {
            format!("{} {n}", spec.preset.short_name())
        };
        let mut body = FixtureBody::default_parallels_pair(String::new(), name, spec.preset);
        body.kind = FixtureKind::ParallelsPair(Box::new(spec));
        pending_cmds.push(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: Some("Add Parallels Fixture".to_string()),
        });
    }

    if ui
        .small_button("+ 1-2-3 Block")
        .on_hover_text(
            "Add an individual imperial (1 x 2 x 3 in) or metric (25 x 50 x 75 mm) 1-2-3 setup block in any of the three face-up orientations (or switch layout to Matched Riser Pair / End Stop)",
        )
        .clicked()
    {
        let spec = SetupBlock123Spec::default();
        let n = setup
            .fixtures
            .iter()
            .filter(|f| matches!(f.kind, FixtureKind::SetupBlock123(_)))
            .count()
            + 1;
        let base_name = if spec.layout == Block123Layout::RiserPair {
            "1-2-3 Setup Blocks"
        } else {
            "1-2-3 Setup Block"
        };
        let name = if n == 1 {
            base_name.to_string()
        } else {
            format!("{base_name} {n}")
        };
        let mut body = FixtureBody::default_setup_block_123(String::new(), name);
        body.kind = FixtureKind::SetupBlock123(Box::new(spec));
        pending_cmds.push(ProjectCommand::AddFixture {
            setup_idx,
            fixture: Box::new(body),
            register_fixture_model: None,
            undo_label: Some("Add 1-2-3 Setup Block".to_string()),
        });
    }
}

/// Renders mounting hints and a capacity error banner when a vise's stock clamping width
/// exceeds its rated `max_jaw_opening`.
pub(super) fn show_vise_capacity_banner(
    ui: &mut egui::Ui,
    kind: &FixtureKind,
    resolved_ok: Option<&ResolvedSetup>,
    display_unit: DisplayUnit,
) {
    let FixtureKind::ViseJaws {
        clamp_axis,
        preset,
        max_jaw_opening,
        ..
    } = kind
    else {
        return;
    };

    if let Some((min_grid, max_grid)) = preset.mounting_grid_range_mm() {
        let tok = ThemeTokens::from_ui(ui);
        ui.colored_label(
            tok.text_muted,
            format!(
                "M6 wasteboard / fixture-plate mounting grid: {} .. {}",
                display_unit.format_length(min_grid),
                display_unit.format_length(max_grid),
            ),
        );
        ui.add_space(3.0);
    }

    if max_jaw_opening.value_mm > 1e-4
        && let Some(rs) = resolved_ok
    {
        let b = rs.stock.aabb_wcs();
        if b.is_valid() {
            let span = match clamp_axis {
                ViseClampAxis::Y => (b.max.y - b.min.y).max(0.0),
                ViseClampAxis::X => (b.max.x - b.min.x).max(0.0),
            };
            if span > max_jaw_opening.value_mm + 1e-4 {
                inline_banner(
                    ui,
                    BannerKind::Error,
                    format!(
                        "Stock span ({}) exceeds vise max jaw opening ({}) -- rotate stock, change clamp axis, or switch to a wider vise.",
                        display_unit.format_length(span),
                        display_unit.format_length(max_jaw_opening.value_mm),
                    ),
                );
                ui.add_space(4.0);
            }
        }
    }
}

/// Renders the Vise Preset, Reversible Jaw Mode, and Low-Profile Base Body rows inside the
/// `FixtureKind::ViseJaws` inspector grid.
///
/// Returns `Some((new_preset, new_jaw_mode))` when the user switches preset or jaw mode so the
/// caller can invoke `FixtureKind::apply_vise_preset`.
#[allow(clippy::too_many_arguments)]
pub(super) fn show_vise_preset_rows(
    f: &mut InspectorForm<'_>,
    preset: &mut VisePreset,
    jaw_mode: &mut InceptionJawMode,
    include_vise_body: &mut bool,
    body_length: &mut chip_math::ParamLength,
    body_height: &mut chip_math::ParamLength,
    max_jaw_opening: &mut chip_math::ParamLength,
) -> Option<(VisePreset, InceptionJawMode)> {
    let prev_preset = *preset;
    let prev_jaw_mode = *jaw_mode;

    f.set_tip("Built-in machinist vise catalog preset (Generic 4\" or Inception Low Profile)")
        .combo(
            "Vise Preset",
            preset,
            &VisePreset::ALL,
            VisePreset::label,
            "Change Vise Preset",
        );

    if *preset == VisePreset::InceptionLowProfile {
        f.set_tip("Reversible jaw orientation: flush serrated face (6 mm grip) or reversed 3 mm smooth step shelf")
            .combo(
                "Jaw Mode",
                jaw_mode,
                &InceptionJawMode::ALL,
                InceptionJawMode::label,
                "Change Vise Jaw Mode",
            );
    }

    f.set_tip("Include the solid vise base body beneath the jaws for collision checking")
        .check(
            "Vise Base Body",
            include_vise_body,
            "Include base body",
            "Toggle Vise Base Body",
        );
    if *include_vise_body {
        f.set_tip("Overall vise base body length along the clamp axis")
            .len("Body Length", body_length, "Edit Vise Body Length");
        f.set_tip("Overall vise height from base bottom to jaw top")
            .len("Body Height", body_height, "Edit Vise Body Height");
    }
    f.set_tip("Maximum rated jaw opening validated against stock span (0 = unchecked)")
        .len(
            "Max Jaw Opening",
            max_jaw_opening,
            "Edit Vise Max Jaw Opening",
        );

    if *preset != prev_preset || *jaw_mode != prev_jaw_mode {
        Some((*preset, *jaw_mode))
    } else {
        None
    }
}

/// Renders all two-column editor rows for [`VBlockSpec`].
pub(super) fn show_vblock_editor_rows(
    f: &mut InspectorForm<'_>,
    spec: &mut VBlockSpec,
    setup_idx: usize,
    sel_idx: usize,
) {
    f.set_tip("Setup WCS axis along which the V-groove channel runs")
        .combo(
            "Groove Axis",
            &mut spec.axis,
            &VBlockAxis::ALL,
            VBlockAxis::label,
            "Change V-Block Axis",
        );
    f.set_tip("Included V-groove angle in degrees (standard precision V-block = 90 deg)")
        .angle_deg(
            "V-Angle",
            &mut spec.v_angle_deg,
            30.0,
            150.0,
            1.0,
            "Edit V-Block Groove Angle",
        );
    f.set_tip("Cross-sectional stock profile seated inside the V-cradle")
        .combo(
            "Stock Profile",
            &mut spec.stock_profile,
            &VBlockStockProfile::ALL,
            VBlockStockProfile::label,
            "Change V-Block Stock Profile",
        );
    f.set_tip("Auto-seat stock tangent to V-walls or place shoulders at an explicit Z datum")
        .combo(
            "Seating Mode",
            &mut spec.seat_mode,
            &VBlockSeatMode::ALL,
            VBlockSeatMode::label,
            "Change V-Block Seating Mode",
        );

    let prev_count = spec.pair_count;
    f.set_tip("Single V-block or matched twin V-block pair spaced along the groove axis")
        .row("Block Count", |ui| {
            ui.selectable_value(&mut spec.pair_count, 1, "Single (1)")
                .on_hover_text("Single centered V-block");
            ui.selectable_value(&mut spec.pair_count, 2, "Matched Pair (2)")
                .on_hover_text("Two matched V-blocks spaced symmetrically along the groove");
        });
    if spec.pair_count != prev_count {
        f.mark_changed("Change V-Block Pair Count");
    }
    if spec.pair_count == 2 {
        f.set_tip("Center-to-center spacing along groove axis (0 = auto-span stock ends)")
            .len(
                "Pair Spacing",
                &mut spec.pair_spacing,
                "Edit V-Block Pair Spacing",
            );
    }

    f.set_tip("Overall V-block width transverse to the V-groove")
        .len("Block Width", &mut spec.block_width, "Edit V-Block Width");
    f.set_tip("Individual V-block length along the V-groove")
        .len(
            "Block Length",
            &mut spec.block_length,
            "Edit V-Block Length",
        );
    f.set_tip("Overall V-block height from base bottom to top flat shoulders")
        .len(
            "Block Height",
            &mut spec.block_height,
            "Edit V-Block Height",
        );
    f.set_tip("Vertical V-groove depth downward from top flat shoulders")
        .len(
            "Groove Depth",
            &mut spec.groove_depth,
            "Edit V-Block Groove Depth",
        );
    f.set_tip("V-block center X offset relative to stock center")
        .len(
            "Center Offset X",
            &mut spec.center_offset_xy[0],
            "Edit V-Block Center Offset X",
        );
    f.set_tip("V-block center Y offset relative to stock center")
        .len(
            "Center Offset Y",
            &mut spec.center_offset_xy[1],
            "Edit V-Block Center Offset Y",
        );
    if spec.seat_mode == VBlockSeatMode::ExplicitZ {
        f.set_tip("Setup Z datum plane anchoring the V-block top flat shoulders")
            .combo(
                "Z Datum",
                &mut spec.z_ref,
                &FixtureZRef::ALL,
                FixtureZRef::label,
                "Change V-Block Z Datum",
            );
    }
    f.set_tip("Signed vertical Z offset applied to the V-block seating height")
        .len("Z Offset", &mut spec.z_offset, "Edit V-Block Z Offset");

    f.set_tip("Include an overhead yoke/bridge strap clamp with vertical clamping screw tower")
        .check(
            "Bridge Clamp",
            &mut spec.include_bridge_clamp,
            "Include overhead bridge clamp",
            "Toggle V-Block Bridge Clamp",
        );
    if spec.include_bridge_clamp {
        let _ = (setup_idx, sel_idx);
        f.set_tip("Width of the overhead bridge clamp bar along the groove axis")
            .len(
                "Bridge Width",
                &mut spec.bridge_width,
                "Edit V-Block Bridge Width",
            );
        f.set_tip("Vertical thickness of the overhead bridge clamp bar")
            .len(
                "Bridge Thick.",
                &mut spec.bridge_thickness,
                "Edit V-Block Bridge Thickness",
            );
        f.set_tip("Vertical gap between top of stock and underside of overhead bridge bar")
            .len(
                "Clamp Clearance",
                &mut spec.clamp_clearance_above_stock,
                "Edit V-Block Bridge Clearance",
            );
        f.set_tip("Diameter of vertical clamping screw tower above bridge")
            .len(
                "Screw Diameter",
                &mut spec.clamp_screw_diameter,
                "Edit V-Block Screw Diameter",
            );
        f.set_tip("Protrusion height of clamping screw head above bridge top")
            .len(
                "Screw Height",
                &mut spec.clamp_screw_height,
                "Edit V-Block Screw Height",
            );
    }
}

/// Renders all two-column editor rows for [`ParallelsSpec`].
pub(super) fn show_parallels_editor_rows(f: &mut InspectorForm<'_>, spec: &mut ParallelsSpec) {
    let prev_preset = spec.preset;
    f.set_tip("Standard matched machinist parallels catalog preset")
        .combo(
            "Parallels Preset",
            &mut spec.preset,
            &ParallelsPreset::ALL,
            ParallelsPreset::label,
            "Change Parallels Preset",
        );
    if spec.preset != prev_preset {
        spec.apply_preset(spec.preset);
    }

    f.set_tip("Clamping axis across which the twin parallel bars are spaced")
        .combo(
            "Clamp Axis",
            &mut spec.clamp_axis,
            &ViseClampAxis::ALL,
            ViseClampAxis::label,
            "Change Parallels Clamp Axis",
        );
    f.set_tip("Thickness of each parallel bar across the clamping axis")
        .len(
            "Bar Thickness",
            &mut spec.parallel_width,
            "Edit Parallels Thickness",
        );
    f.set_tip("Vertical elevation height of each parallel bar")
        .len(
            "Bar Height",
            &mut spec.parallel_height,
            "Edit Parallels Height",
        );
    f.set_tip("Length of each parallel bar along the non-clamping axis")
        .len(
            "Bar Length",
            &mut spec.parallel_length,
            "Edit Parallels Length",
        );
    f.set_tip("Automatically align outer parallel faces flush with the stock clamping edges")
        .check(
            "Auto-Space",
            &mut spec.auto_space_to_stock,
            "Align flush to stock edges",
            "Toggle Parallels Auto-Space",
        );
    if !spec.auto_space_to_stock {
        f.set_tip("Explicit outer-to-outer span across the clamping axis")
            .len(
                "Outer Span",
                &mut spec.explicit_spacing,
                "Edit Parallels Outer Span",
            );
    }
    f.set_tip("Setup Z datum plane where the top supporting faces of the parallels seat")
        .combo(
            "Top Z Datum",
            &mut spec.z_top_ref,
            &FixtureZRef::ALL,
            FixtureZRef::label,
            "Change Parallels Z Datum",
        );
    f.set_tip("Signed vertical Z offset from Top Z Datum").len(
        "Z Offset",
        &mut spec.z_offset,
        "Edit Parallels Z Offset",
    );
    f.set_tip("Offset of parallel bars along their length relative to stock center")
        .len(
            "Slide Offset",
            &mut spec.center_offset_along_bar,
            "Edit Parallels Slide Offset",
        );
}

/// Renders all two-column editor rows for [`SetupBlock123Spec`].
pub(super) fn show_block123_editor_rows(
    f: &mut InspectorForm<'_>,
    spec: &mut SetupBlock123Spec,
    setup_idx: usize,
    sel_idx: usize,
    display_unit: DisplayUnit,
) {
    f.set_tip(
        "Imperial 1\" x 2\" x 3\" (25.4 x 50.8 x 76.2 mm) or Metric 25 x 50 x 75 mm standard",
    )
    .combo(
        "Block Standard",
        &mut spec.standard,
        &Block123Standard::ALL,
        Block123Standard::label,
        "Change 1-2-3 Block Standard",
    );

    let prev_ori = spec.orientation;
    f.set_tip("Select which orthogonal face-up height sits vertically along WCS Z")
        .row("Orientation", |ui| {
            let chips = [
                (Block123Orientation::Flat1Up, "1\" / 25 mm"),
                (Block123Orientation::OnEdge2Up, "2\" / 50 mm"),
                (Block123Orientation::Standing3Up, "3\" / 75 mm"),
            ];
            for (ori, short_lbl) in chips {
                ui.selectable_value(&mut spec.orientation, ori, short_lbl)
                    .on_hover_text(ori.label());
            }
        });
    if spec.orientation != prev_ori {
        f.mark_changed("Change 1-2-3 Block Orientation");
    }

    let dims = spec.block_dimensions_mm();
    f.set_tip("Active X x Y x Z dimensions of each setup block in the selected orientation")
        .mono_row(
            "Active Size",
            format!(
                "{} x {} x {} (H = {})",
                display_unit.format_length(dims[0]),
                display_unit.format_length(dims[1]),
                display_unit.format_length(dims[2]),
                display_unit.format_length(spec.height_mm()),
            ),
        );

    f.set_tip(
        "Single individual setup block (default), twin matched risers beneath stock, or repeatable side end stop",
    )
    .combo(
        "Layout",
        &mut spec.layout,
        &Block123Layout::ALL,
        Block123Layout::label,
        "Change 1-2-3 Block Layout",
    );

    let (x_lbl, x_tip, y_lbl, y_tip) = if spec.layout == Block123Layout::RiserPair {
        (
            "Offset X",
            "Pair midpoint X offset from stock center in Setup WCS",
            "Offset Y",
            "Pair midpoint Y offset from stock center in Setup WCS",
        )
    } else {
        (
            "Position X",
            "Block center X position in Setup WCS",
            "Position Y",
            "Block center Y position in Setup WCS",
        )
    };
    f.set_tip(x_tip)
        .len(x_lbl, &mut spec.anchor_xy[0], "Edit 1-2-3 Block Anchor X");
    f.set_tip(y_tip)
        .len(y_lbl, &mut spec.anchor_xy[1], "Edit 1-2-3 Block Anchor Y");
    if spec.layout == Block123Layout::RiserPair {
        f.set_tip("Center-to-center spacing between twin riser blocks along local Y")
            .len(
                "Pair Spacing",
                &mut spec.pair_spacing,
                "Edit 1-2-3 Block Pair Spacing",
            );
    }
    if f.set_tip("Yaw rotation of 1-2-3 setup block(s) in Setup XY plane (deg)")
        .row("Yaw Rotation", |ui| {
            drag_angle_deg_with_step90(
                ui,
                ("b123_yaw", setup_idx, sel_idx),
                &mut spec.yaw_deg,
                -360.0,
                360.0,
                INPUT_COL_WIDTH - 12.0,
            )
        })
    {
        f.mark_changed("Edit 1-2-3 Block Yaw");
    }

    f.set_tip(
        "Setup Z datum plane anchoring the block top face (risers) or bottom face (end stop)",
    )
    .combo(
        "Z Datum",
        &mut spec.z_ref,
        &FixtureZRef::ALL,
        FixtureZRef::label,
        "Change 1-2-3 Block Z Datum",
    );
    f.set_tip("Signed vertical Z offset from Z Datum").len(
        "Z Offset",
        &mut spec.z_offset,
        "Edit 1-2-3 Block Z Offset",
    );
}

/// Renders live analytic readout cards beneath the geometry editor for `VBlock` and `ParallelsPair`.
pub(super) fn show_catalog_fixture_readout_card(
    ui: &mut egui::Ui,
    kind: &FixtureKind,
    resolved_ok: Option<&ResolvedSetup>,
    display_unit: DisplayUnit,
) {
    let Some(rs) = resolved_ok else {
        return;
    };
    let fmt = |v| display_unit.format_length(v);
    match kind {
        FixtureKind::VBlock(spec) => {
            let s = spec.resolve_seating(&rs.stock);
            ui.add_space(5.0);
            static_card(ui, Some("Resolved V-Block Seating"), |ui| {
                ui.monospace(format!("V-Vertex Z:       {}", fmt(s.v_vertex_z_wcs_mm)));
                ui.monospace(format!("Shoulder Top Z:   {}", fmt(s.block_top_z_wcs_mm)));
                ui.monospace(format!(
                    "Base Bottom Z:    {}",
                    fmt(s.block_bottom_z_wcs_mm)
                ));
                ui.monospace(format!(
                    "Mouth Half-Width: {}",
                    fmt(s.v_mouth_half_width_mm)
                ));
                ui.monospace(format!(
                    "V-Wall Contact:   {}",
                    if s.contacts_v_walls {
                        "Seated on V-walls"
                    } else {
                        "Lip-seated (stock wider than V-mouth)"
                    }
                ));
            });
        }
        FixtureKind::ParallelsPair(spec) => {
            let e = spec.resolved_elevation_summary(&rs.stock);
            ui.add_space(5.0);
            static_card(ui, Some("Stock Elevation & Through-Cut Channel"), |ui| {
                ui.monospace(format!(
                    "Stock Bottom Z:   {}",
                    fmt(e.stock_bottom_z_wcs_mm)
                ));
                ui.monospace(format!("Table / Bed Z:    {}", fmt(e.bed_z_wcs_mm)));
                ui.monospace(format!(
                    "Through-Cut Clr.: {}",
                    fmt(e.through_cut_clearance_mm)
                ));
                ui.monospace(format!(
                    "Clear Channel W:  {} (outer span {})",
                    fmt(e.clear_channel_width_mm),
                    fmt(e.outer_span_mm),
                ));
            });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use chip_cam::{
        Block123Orientation, FixtureBody, FixtureKind, InceptionJawMode, ParallelsPreset,
        VisePreset,
    };
    use chip_project::ProjectDocument;

    use crate::{
        panels::{
            SetupTab, ViewportPickMode,
            setup_inspector::{FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector},
        },
        theme::{AppTheme, apply_theme},
    };

    #[test]
    fn catalog_fixture_editors_layout_stability_dark_and_light() {
        let mut proj = ProjectDocument::new("Catalog Fixture Layout Stability");
        let setup = &mut proj.setups[0];
        setup.fixtures.push(FixtureBody::default_vise_preset(
            "vise_inc",
            "Inception Low Profile Vise",
            VisePreset::InceptionLowProfile,
            InceptionJawMode::StepSmooth3mm,
        ));
        let mut vb = FixtureBody::default_vblock("vb_1", "Precision V-Block");
        if let FixtureKind::VBlock(spec) = &mut vb.kind {
            spec.include_bridge_clamp = true;
            spec.pair_count = 2;
        }
        setup.fixtures.push(vb);
        setup.fixtures.push(FixtureBody::default_parallels_pair(
            "par_1",
            "3mm Parallels Pair",
            ParallelsPreset::Thin3mm,
        ));
        let mut b123 = FixtureBody::default_setup_block_123("b123_1", "1-2-3 Setup Blocks");
        if let FixtureKind::SetupBlock123(spec) = &mut b123.kind {
            spec.orientation = Block123Orientation::OnEdge2Up;
        }
        setup.fixtures.push(b123);

        let empty_doc = chip_cad::CadDocument::empty();
        let rs = match proj.setups[0].resolve_with_sketches(
            &empty_doc,
            &proj.sketches,
            proj.display_units,
        ) {
            Ok(rs) => rs,
            Err(err) => panic!("resolve setup failed: {err}"),
        };

        for theme in [AppTheme::Dark, AppTheme::Light] {
            for sel_idx in 0..4usize {
                let ctx = egui::Context::default();
                apply_theme(&ctx, theme);
                let mut doc_session = chip_project::ProjectSession::new(proj.clone());
                let mut cur_tab = SetupTab::Fixtures;
                let mut pick = ViewportPickMode::InspectEntity;
                let mut selected = Some(sel_idx);
                let mut show_fix = true;
                let mut show_27 = false;
                let mut show_z = false;
                let mut open_mm = false;
                let mut open_post = None;
                let mut mch_changed = false;
                let mut sw_mch = None;
                let mut imp_fix = false;
                let mut open_fj = false;
                let mut open_fp = false;
                let mut open_sj = false;
                let mut settled_size: Option<egui::Vec2> = None;

                for frame in 0..8 {
                    let mut panel_rect = egui::Rect::NOTHING;
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(420.0, 960.0),
                            )),
                            time: Some(frame as f64 * 0.016),
                            ..Default::default()
                        },
                        |ui| {
                            let resp = egui::Window::new(format!("catalog_fix_stab_{sel_idx}"))
                                .default_width(390.0)
                                .max_width(400.0)
                                .max_height(880.0)
                                .show(ui.ctx(), |ui| {
                                    let _ = show_setup_inspector(
                                        ui,
                                        SetupInspectorCtx {
                                            doc_session: &mut doc_session,
                                            setup_idx: 0,
                                            project_dir: None,
                                            cad_doc: Some(&empty_doc),
                                            resolved: Some(Ok(&rs)),
                                            resolved_fixtures: &[],
                                            fixture_safety: FixtureSafetySummary::default(),
                                            tab: &mut cur_tab,
                                            pick_mode: &mut pick,
                                            selected_fixture_idx: &mut selected,
                                            show_fixtures: &mut show_fix,
                                            show_27pt_dots: &mut show_27,
                                            show_z_planes: &mut show_z,
                                            machines: &[],
                                            open_machine_manager: &mut open_mm,
                                            open_post_inspector: &mut open_post,
                                            machine_changed: &mut mch_changed,
                                            switch_machine_id: &mut sw_mch,
                                            import_fixture_requested: &mut imp_fix,
                                            open_flip_jig_wizard: &mut open_fj,
                                            open_fixture_plate_wizard: &mut open_fp,
                                            open_soft_jaw_wizard: &mut open_sj,
                                            multi_part: None,
                                        },
                                    );
                                });
                            if let Some(inner) = resp {
                                panel_rect = inner.response.rect;
                            }
                        },
                    );
                    out.textures_delta.clear();
                    if frame == 3 {
                        settled_size = Some(panel_rect.size());
                    } else if frame > 3
                        && let Some(base) = settled_size
                    {
                        let dx = (panel_rect.width() - base.x).abs();
                        let dy = (panel_rect.height() - base.y).abs();
                        assert!(
                            dx <= 1.0 && dy <= 1.0,
                            "catalog fixture editor #{sel_idx} ({theme:?}) frame {frame} drifted ({dx:.2}, {dy:.2}) px"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn duplicate_block123_offsets_cleanly_beside_original_without_overlap() {
        use chip_cam::{Block123Layout, Block123Standard};

        let mut b1 = FixtureBody::default_setup_block_123("b123_1", "1-2-3 Setup Block");
        if let FixtureKind::SetupBlock123(spec) = &b1.kind {
            assert_eq!(spec.layout, Block123Layout::Single);
            assert_eq!(spec.standard, Block123Standard::Imperial123);
        } else {
            panic!("expected SetupBlock123");
        }
        b1.offset_for_duplicate();
        if let FixtureKind::SetupBlock123(spec) = &mut b1.kind {
            // Flat imperial 1-2-3 block width along X is 76.2 mm -> offset by 76.2 + 10.0 = 86.2 mm
            assert!(
                (spec.anchor_xy[0].value_mm - 86.2).abs() < 1e-6,
                "expected +86.2 mm X offset, got {}",
                spec.anchor_xy[0].value_mm
            );
            // Rotated 90 deg -> X span is 50.8 mm -> next offset adds 50.8 + 10.0 = 60.8 mm
            spec.yaw_deg = 90.0;
        }
        b1.offset_for_duplicate();
        if let FixtureKind::SetupBlock123(spec) = &b1.kind {
            assert!(
                (spec.anchor_xy[0].value_mm - (86.2 + 60.8)).abs() < 1e-6,
                "expected +147.0 mm X offset after 90-deg duplicate, got {}",
                spec.anchor_xy[0].value_mm
            );
        }
    }
}
