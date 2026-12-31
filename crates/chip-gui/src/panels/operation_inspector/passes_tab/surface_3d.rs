use chip_cam::{
    Adaptive3DParams, AdaptiveCutDirection, Parallel3DParams, ParallelCutDirection, Pencil3DParams,
    Rotary2LinearParams, Rotary4AxisPattern, Rotary4AxisSimParams, RotaryCutDirection,
    RotaryPatternMode, RotaryTiltMode, Scallop3DParams, Waterline3DParams, WaterlineOrderMode,
};
use chip_math::ParamLength;

use super::PassItemCtx;
use crate::widgets::section_card;

pub(super) struct Waterline3DParamsUiCtx<'a> {
    pub p: &'a mut Waterline3DParams,
    pub max_stepdown: &'a mut ParamLength,
    pub even_stepdowns: &'a mut bool,
    pub item: PassItemCtx<'a>,
}

pub(super) fn show_waterline3d_params(ui: &mut egui::Ui, ctx: Waterline3DParamsUiCtx<'_>) {
    let Waterline3DParamsUiCtx {
        p,
        max_stepdown,
        even_stepdowns,
        mut item,
    } = ctx;
    let (setup_idx, op_idx) = item.ids();

    section_card(
        ui,
        ("wl3d_passes_card", setup_idx, op_idx),
        "3D Waterline / Z-Level Passes",
        true,
        |ui| {
            item.grid(ui, "wl3d_passes_grid", |f| {
                f.set_tip("Primary maximum vertical Z stepdown (ap) between waterline contour slices");
                f.len("Maximum Stepdown", max_stepdown, "Edit Max Stepdown");
                f.set_tip("Subdivide Z-levels automatically on shallow slopes to keep cusp height within target");
                f.check(
                    "Adaptive Stepdown",
                    &mut p.adaptive_stepdown,
                    "Subdivide shallow Z bands",
                    "Toggle Waterline Adaptive Stepdown",
                );
                if p.adaptive_stepdown {
                    f.set_tip("Minimum vertical Z-step clamp when subdividing shallow slopes");
                    f.len(
                        "Min Stepdown",
                        &mut p.min_stepdown,
                        "Edit Waterline Min Stepdown",
                    );
                    f.set_tip("Target maximum scallop/cusp height driving adaptive Z refinement");
                    f.len(
                        "Max Cusp Height",
                        &mut p.max_cusp_height,
                        "Edit Waterline Max Cusp Height",
                    );
                } else {
                    f.set_tip(
                        "Divide total Z span into equal stepdowns up to Maximum Stepdown instead of fixed descending increments with a shorter final remainder",
                    );
                    f.check(
                        "Even Stepdowns",
                        even_stepdowns,
                        "Equalize Z Levels",
                        "Toggle Even Stepdowns",
                    );
                }
                f.set_tip("Automatically inject exact Z-levels on detected horizontal flat plateaus");
                f.check(
                    "Detect Flats",
                    &mut p.detect_flats,
                    "Land on flat plateaus",
                    "Toggle Waterline Detect Flats",
                );
                f.set_tip("Minimum surface slope angle included (0° = flat horizontal, 90° = vertical wall)");
                if f.angle_deg(
                    "Min Slope (°)",
                    &mut p.min_slope_deg,
                    0.0,
                    89.0,
                    1.0,
                    "Edit Waterline Min Slope",
                ) && p.max_slope_deg < p.min_slope_deg
                {
                    p.max_slope_deg = p.min_slope_deg;
                }
                f.set_tip("Maximum surface slope angle included (0° = flat horizontal, 90° = vertical wall)");
                f.angle_deg(
                    "Max Slope (°)",
                    &mut p.max_slope_deg,
                    p.min_slope_deg.max(1.0),
                    90.0,
                    1.0,
                    "Edit Waterline Max Slope",
                );
                f.set_tip("Order waterline contours top-down by Z level or finish each island/boss before retracting");
                f.combo(
                    "Pass Ordering",
                    &mut p.order_mode,
                    &WaterlineOrderMode::ALL,
                    |m| m.label(),
                    "Change Waterline Ordering",
                );
                f.set_tip("Climb milling keeps workpiece material to the right of tool travel");
                f.check(
                    "Cut Direction",
                    &mut p.climb_milling,
                    "Climb Milling",
                    "Toggle Waterline Climb Milling",
                );
                f.set_tip("Helical / contour-following ramp angle when descending to each Z level");
                f.angle_deg(
                    "Ramp Angle",
                    &mut p.ramp_angle_deg,
                    0.5,
                    20.0,
                    0.25,
                    "Edit Waterline Ramp Angle",
                );
            });
        },
    );
}

pub(super) fn show_adaptive3d_params(
    ui: &mut egui::Ui,
    p: &mut Adaptive3DParams,
    mut item: PassItemCtx<'_>,
) {
    let (setup_idx, op_idx) = item.ids();
    let def = Adaptive3DParams::default();
    let adv_non_default = (p.adaptive.micro_lift_z.value_mm - def.adaptive.micro_lift_z.value_mm)
        .abs()
        > 1e-6
        || (p.adaptive.no_engagement_feed_multiplier - def.adaptive.no_engagement_feed_multiplier)
            .abs()
            > 1e-6;

    section_card(
        ui,
        ("a3d_passes_card", setup_idx, op_idx, item.op_id()),
        "3D Adaptive Roughing",
        true,
        |ui| {
            item.grid(ui, "a3d_passes_grid", |f| {
                f.set_tip("Maximum radial engagement (ae) maintained across constant-load trochoidal peels");
                f.len(
                    "Optimal Load (ae)",
                    &mut p.adaptive.optimal_load,
                    "Edit 3D Adaptive Optimal Load",
                );
                f.set_tip("Minimum trochoidal loop radius permitted in tight 3D pockets and corners");
                f.len(
                    "Min Trochoid R",
                    &mut p.adaptive.min_trochoid_radius,
                    "Edit 3D Adaptive Min Trochoid Radius",
                );
                f.set_tip("Primary coarse roughing Z stepdown (ap)");
                f.len(
                    "Rough Stepdown",
                    &mut p.max_roughing_stepdown,
                    "Edit 3D Adaptive Rough Stepdown",
                );
                f.set_tip("Intermediate fine Z step-up height peeling sloped terraces between coarse levels");
                f.len(
                    "Fine Step-Up",
                    &mut p.fine_stepdown,
                    "Edit 3D Adaptive Fine Step-Up",
                );
                f.set_tip("Automatically inject exact Z-levels on detected horizontal flat plateaus");
                f.check(
                    "Detect Flats",
                    &mut p.detect_flats,
                    "Land on flat plateaus",
                    "Toggle 3D Adaptive Detect Flats",
                );
                if p.detect_flats {
                    f.set_tip(
                        "Minimum horizontal plateau area required to inject an exact flat-landing Z level",
                    );
                    f.area_mm2(
                        "Min Flat Area",
                        &mut p.flat_area_min_mm2,
                        0.1,
                        100_000.0,
                        "Edit 3D Adaptive Min Flat Area",
                    );
                }
                f.set_tip("Boost feedrate automatically to maintain constant chip thickness at light radial loads");
                f.check(
                    "Chip Thinning",
                    &mut p.adaptive.auto_chip_thinning,
                    "Compensate Feedrate",
                    "Toggle 3D Adaptive Chip Thinning",
                );
                if p.adaptive.auto_chip_thinning {
                    f.set_tip("Upper cap on radial chip-thinning feedrate multiplier");
                    f.drag(
                        "Max RCT Boost",
                        &mut p.adaptive.max_thinning_feed_multiplier,
                        1.0..=3.5,
                        0.05,
                        "x",
                        "Edit 3D Adaptive Max Chip-Thinning Multiplier",
                    );
                }
                f.set_tip("Preferred milling direction along trochoidal peels");
                f.combo(
                    "Cut Direction",
                    &mut p.adaptive.cut_direction,
                    &AdaptiveCutDirection::ALL,
                    |d| d.label(),
                    "Change 3D Adaptive Cut Direction",
                );
            });
            ui.add_space(4.0);
            item.collapsible_card_grid(
                ui,
                "a3d_adv_card",
                "Advanced Sampling & Tolerance",
                adv_non_default,
                |f| {
                    f.set_tip("Small Z micro-lift during high-speed non-cutting stay-down links");
                    f.len(
                        "Micro-Lift Z",
                        &mut p.adaptive.micro_lift_z,
                        "Edit 3D Adaptive Micro-Lift",
                    );
                    f.set_tip(
                        "Feedrate multiplier applied during high-speed non-cutting stay-down links",
                    );
                    f.drag(
                        "Stay-Down Feed",
                        &mut p.adaptive.no_engagement_feed_multiplier,
                        1.0..=5.0,
                        0.1,
                        "x",
                        "Edit 3D Adaptive Stay-Down Feed Multiplier",
                    );
                },
            );
        },
    );
}

pub(super) fn show_parallel3d_params(
    ui: &mut egui::Ui,
    p: &mut Parallel3DParams,
    mut item: PassItemCtx<'_>,
) {
    let (setup_idx, op_idx) = item.ids();
    let def = Parallel3DParams::default();
    let adv_non_default = (p.sample_step.value_mm - def.sample_step.value_mm).abs() > 1e-6
        || (p.smoothing_tolerance.value_mm - def.smoothing_tolerance.value_mm).abs() > 1e-6;

    section_card(
        ui,
        ("par3d_passes_card", setup_idx, op_idx, item.op_id()),
        "3D Parallel / Raster Finishing",
        true,
        |ui| {
            item.grid(ui, "par3d_passes_grid", |f| {
                f.set_tip("Automatically compute raster stepover from target surface cusp height and ball/corner radius");
                f.check(
                    "Cusp Stepover",
                    &mut p.use_cusp_height,
                    "Use Cusp Height",
                    "Toggle Parallel Cusp-Driven Stepover",
                );
                if p.use_cusp_height {
                    f.set_tip("Target maximum scallop/cusp height between parallel raster passes");
                    f.len(
                        "Target Cusp Height",
                        &mut p.cusp_height,
                        "Edit Parallel Cusp Height",
                    );
                } else {
                    f.set_tip("Explicit horizontal XY spacing between consecutive raster scanlines");
                    f.len("Stepover", &mut p.stepover, "Edit Parallel Stepover");
                }
                f.set_tip("Scanline orientation angle in degrees (0° = along +X, 90° = along +Y)");
                f.angle_deg(
                    "Pass Angle",
                    &mut p.pass_angle_deg,
                    -180.0,
                    180.0,
                    1.0,
                    "Edit Parallel Pass Angle",
                );
                f.set_tip("Add a second perpendicular raster pass at Pass Angle + 90°");
                f.check(
                    "Cross-Pass (+90°)",
                    &mut p.cross_pass,
                    "Add +90° Pass",
                    "Toggle Parallel Cross-Pass",
                );
                f.set_tip("Traversal direction along consecutive raster scanlines");
                f.combo(
                    "Cut Direction",
                    &mut p.cut_direction,
                    &ParallelCutDirection::ALL,
                    |d| d.label(),
                    "Change Parallel Cut Direction",
                );
                f.set_tip("Minimum surface slope angle included (0° = flat horizontal, 90° = vertical wall)");
                if f.angle_deg(
                    "Min Slope (°)",
                    &mut p.min_slope_deg,
                    0.0,
                    89.0,
                    1.0,
                    "Edit Parallel Min Slope",
                ) && p.max_slope_deg < p.min_slope_deg
                {
                    p.max_slope_deg = p.min_slope_deg;
                }
                f.set_tip("Maximum surface slope angle included (0° = flat horizontal, 90° = vertical wall)");
                f.angle_deg(
                    "Max Slope (°)",
                    &mut p.max_slope_deg,
                    p.min_slope_deg.max(1.0),
                    90.0,
                    1.0,
                    "Edit Parallel Max Slope",
                );
            });
            ui.add_space(4.0);
            item.collapsible_card_grid(
                ui,
                "par3d_adv_card",
                "Advanced Sampling & Tolerance",
                adv_non_default,
                |f| {
                    f.set_tip("Along-pass Drop-Cutter sampling pitch");
                    f.len(
                        "Sample Pitch",
                        &mut p.sample_step,
                        "Edit Parallel Sample Pitch",
                    );
                    f.set_tip("3D chord decimation tolerance keeping G-code compact while preserving smooth curves");
                    f.len(
                        "Smoothing Tol",
                        &mut p.smoothing_tolerance,
                        "Edit Parallel Smoothing Tolerance",
                    );
                },
            );
        },
    );
}

pub(super) fn show_scallop3d_params(
    ui: &mut egui::Ui,
    p: &mut Scallop3DParams,
    mut item: PassItemCtx<'_>,
) {
    let (setup_idx, op_idx) = item.ids();
    let def = Scallop3DParams::default();
    let adv_non_default =
        (p.smoothing_tolerance.value_mm - def.smoothing_tolerance.value_mm).abs() > 1e-6;

    section_card(
        ui,
        ("sc3d_passes_card", setup_idx, op_idx, item.op_id()),
        "3D Constant-Scallop Finishing",
        true,
        |ui| {
            item.grid(ui, "sc3d_passes_grid", |f| {
                f.set_tip("Target uniform 3D scallop/cusp height across shallow crests and steep walls");
                f.len(
                    "Target Cusp Height",
                    &mut p.cusp_height,
                    "Edit Scallop Cusp Height",
                );
                f.set_tip("Maximum 3D surface arc-length stepover clamp");
                f.len(
                    "Max Stepover",
                    &mut p.max_stepover,
                    "Edit Scallop Max Stepover",
                );
                f.set_tip("Minimum 3D surface arc-length stepover clamp");
                f.len(
                    "Min Stepover",
                    &mut p.min_stepover,
                    "Edit Scallop Min Stepover",
                );
                f.set_tip("Order iso-contours from interior peaks outward instead of boundary inward");
                f.check(
                    "Ordering",
                    &mut p.inside_out,
                    "Inside -> Out",
                    "Toggle Scallop Inside-Out Ordering",
                );
                f.set_tip("Climb milling keeps workpiece material to the right of tool travel");
                f.check(
                    "Cut Direction",
                    &mut p.climb_milling,
                    "Climb Milling",
                    "Toggle Scallop Climb Milling",
                );
                f.set_tip("Minimum surface slope angle included (0° = flat horizontal, 90° = vertical wall)");
                if f.angle_deg(
                    "Min Slope (°)",
                    &mut p.min_slope_deg,
                    0.0,
                    89.0,
                    1.0,
                    "Edit Scallop Min Slope",
                ) && p.max_slope_deg < p.min_slope_deg
                {
                    p.max_slope_deg = p.min_slope_deg;
                }
                f.set_tip("Maximum surface slope angle included (0° = flat horizontal, 90° = vertical wall)");
                f.angle_deg(
                    "Max Slope (°)",
                    &mut p.max_slope_deg,
                    p.min_slope_deg.max(1.0),
                    90.0,
                    1.0,
                    "Edit Scallop Max Slope",
                );
            });
            ui.add_space(4.0);
            item.collapsible_card_grid(
                ui,
                "sc3d_adv_card",
                "Advanced Sampling & Tolerance",
                adv_non_default,
                |f| {
                    f.set_tip("3D chord decimation tolerance keeping G-code compact");
                    f.len(
                        "Smoothing Tol",
                        &mut p.smoothing_tolerance,
                        "Edit Scallop Smoothing Tolerance",
                    );
                },
            );
        },
    );
}

pub(super) fn show_pencil3d_params(
    ui: &mut egui::Ui,
    p: &mut Pencil3DParams,
    mut item: PassItemCtx<'_>,
) {
    let (setup_idx, op_idx) = item.ids();
    let def = Pencil3DParams::default();
    let adv_non_default =
        (p.smoothing_tolerance.value_mm - def.smoothing_tolerance.value_mm).abs() > 1e-6;

    section_card(
        ui,
        ("pen3d_passes_card", setup_idx, op_idx, item.op_id()),
        "3D Pencil / Fillet Cleanup",
        true,
        |ui| {
            item.grid(ui, "pen3d_passes_grid", |f| {
                f.set_tip("Diameter of the larger previous/reference ball endmill used to detect unmachined concave creases");
                f.len(
                    "Reference Tool Ø",
                    &mut p.reference_tool_diameter,
                    "Edit Pencil Reference Tool Diameter",
                );
                f.set_tip("Minimum residual fillet thickness required to trigger a concave valley pass");
                f.len(
                    "Valley Threshold",
                    &mut p.valley_threshold,
                    "Edit Pencil Valley Threshold",
                );
                f.set_tip("Optional extra lateral cleanup passes offset on each side of detected valley centerlines (0 = centerline only)");
                f.drag(
                    "Offset Passes",
                    &mut p.num_offset_passes,
                    0..=4,
                    0.25,
                    "",
                    "Edit Pencil Offset Pass Count",
                );
                if p.num_offset_passes > 0 {
                    f.set_tip("Lateral stepover distance between multi-pass pencil offsets");
                    f.len(
                        "Offset Stepover",
                        &mut p.offset_stepover,
                        "Edit Pencil Offset Stepover",
                    );
                }
            });
            ui.add_space(4.0);
            item.collapsible_card_grid(
                ui,
                "pen3d_adv_card",
                "Advanced Sampling & Tolerance",
                adv_non_default,
                |f| {
                    f.set_tip("3D chord decimation tolerance keeping G-code compact");
                    f.len(
                        "Smoothing Tol",
                        &mut p.smoothing_tolerance,
                        "Edit Pencil Smoothing Tolerance",
                    );
                },
            );
        },
    );
}

pub(super) fn show_rotary2linear_params(
    ui: &mut egui::Ui,
    p: &mut Rotary2LinearParams,
    mut item: PassItemCtx<'_>,
) {
    let (setup_idx, op_idx) = item.ids();
    let def = Rotary2LinearParams::default();
    let adv_non_default = (p.angular_sample_deg - def.angular_sample_deg).abs() > 1e-6
        || (p.axial_sample_step.value_mm - def.axial_sample_step.value_mm).abs() > 1e-6
        || (p.smoothing_tolerance.value_mm - def.smoothing_tolerance.value_mm).abs() > 1e-6;

    section_card(
        ui,
        ("rot2lin_passes_card", setup_idx, op_idx, item.op_id()),
        "4th-Axis Rotary Surfacing (Z+X / Z+Y)",
        true,
        |ui| {
            item.grid(ui, "rot2lin_passes_grid", |f| {
                f.set_tip("Continuous helical spiral around the shaft or lengthwise axial parallel passes");
                f.combo(
                    "Pattern",
                    &mut p.pattern,
                    &RotaryPatternMode::ALL,
                    RotaryPatternMode::label,
                    "Change Rotary Surfacing Pattern",
                );
                f.set_tip("Pass traversal ordering (Zig-Zag minimizes retracts; Climb/Conventional are unidirectional)");
                f.combo(
                    "Cut Direction",
                    &mut p.cut_direction,
                    &RotaryCutDirection::ALL,
                    RotaryCutDirection::label,
                    "Change Rotary Cut Direction",
                );
                f.set_tip("Derive helical/angular stepover automatically from target ball/bull-nose cusp height");
                f.check(
                    "Stepover Mode",
                    &mut p.use_cusp_height,
                    "Use Target Cusp Height",
                    "Toggle Rotary Cusp Stepover",
                );
                if p.use_cusp_height {
                    f.set_tip("Target surface scallop/cusp height across the cylindrical profile");
                    f.len("Target Cusp", &mut p.cusp_height, "Edit Rotary Cusp Height");
                } else {
                    f.set_tip("Axial pitch per revolution (Spiral) or circumferential lane spacing (Axial Parallel)");
                    f.len("Stepover", &mut p.stepover, "Edit Rotary Stepover");
                }
            });
            ui.add_space(4.0);
            item.collapsible_card_grid(
                ui,
                "rot2lin_adv_card",
                "Advanced Sampling & Tolerance",
                adv_non_default,
                |f| {
                    f.set_tip("Angular Drop-Cutter sampling resolution around the rotary axis");
                    f.angle_deg(
                        "Angular Sample",
                        &mut p.angular_sample_deg,
                        0.5,
                        15.0,
                        0.25,
                        "Edit Rotary Angular Sample",
                    );
                    f.set_tip("Axial Drop-Cutter sampling pitch along the rotary axis");
                    f.len(
                        "Axial Sample",
                        &mut p.axial_sample_step,
                        "Edit Rotary Axial Sample",
                    );
                    f.set_tip(
                        "Chord decimation tolerance keeping G93 4-axis code smooth and compact",
                    );
                    f.len(
                        "Smoothing Tol",
                        &mut p.smoothing_tolerance,
                        "Edit Rotary Smoothing Tolerance",
                    );
                },
            );
        },
    );
}

pub(super) fn show_rotary4axis_sim_params(
    ui: &mut egui::Ui,
    p: &mut Rotary4AxisSimParams,
    mut item: PassItemCtx<'_>,
) {
    let (setup_idx, op_idx) = item.ids();
    let def = Rotary4AxisSimParams::default();
    let adv_non_default = p.tilt_smoothing_window != def.tilt_smoothing_window
        || (p.angular_sample_deg - def.angular_sample_deg).abs() > 1e-6
        || (p.axial_sample_step.value_mm - def.axial_sample_step.value_mm).abs() > 1e-6
        || (p.smoothing_tolerance.value_mm - def.smoothing_tolerance.value_mm).abs() > 1e-6;

    section_card(
        ui,
        ("rot4ax_passes_card", setup_idx, op_idx, item.op_id()),
        "Simultaneous 4-Axis (X+Y+Z+A/B)",
        true,
        |ui| {
            item.grid(ui, "rot4ax_passes_grid", |f| {
                f.set_tip("Continuous 4-axis simultaneous helical spiral or axial/helical flowline lanes");
                f.combo(
                    "Pattern",
                    &mut p.pattern,
                    &Rotary4AxisPattern::ALL,
                    Rotary4AxisPattern::label,
                    "Change Simultaneous 4-Axis Pattern",
                );
                f.set_tip("How off-centerline lateral cross-axis shift is computed during 4-axis motion");
                f.combo(
                    "Tilt / Offset",
                    &mut p.tilt_mode,
                    &RotaryTiltMode::ALL,
                    RotaryTiltMode::label,
                    "Change Simultaneous 4-Axis Tilt Mode",
                );
                match p.tilt_mode {
                    RotaryTiltMode::SurfaceNormalAutoTilt => {
                        f.set_tip("Maximum effective off-centerline tilt angle aligned with local helical flank normals");
                        f.angle_deg(
                            "Max Auto Tilt",
                            &mut p.max_tilt_deg,
                            0.0,
                            40.0,
                            0.5,
                            "Edit 4-Axis Max Auto Tilt",
                        );
                    }
                    RotaryTiltMode::FixedLateralOffset => {
                        f.set_tip("Fixed cross-axis offset off the rotary centerline (cuts with cutter periphery instead of tip center)");
                        f.len(
                            "Lateral Offset",
                            &mut p.lateral_offset,
                            "Edit 4-Axis Lateral Offset",
                        );
                    }
                }
                f.set_tip("Pass traversal ordering");
                f.combo(
                    "Cut Direction",
                    &mut p.cut_direction,
                    &RotaryCutDirection::ALL,
                    RotaryCutDirection::label,
                    "Change 4-Axis Cut Direction",
                );
                f.set_tip("Derive stepover automatically from target ball/bull-nose cusp height");
                f.check(
                    "Stepover Mode",
                    &mut p.use_cusp_height,
                    "Use Target Cusp Height",
                    "Toggle 4-Axis Cusp Stepover",
                );
                if p.use_cusp_height {
                    f.set_tip("Target surface cusp height across helical flanks");
                    f.len("Target Cusp", &mut p.cusp_height, "Edit 4-Axis Cusp Height");
                } else {
                    f.set_tip("Axial pitch per revolution (Spiral) or circumferential spacing (Flowline)");
                    f.len("Stepover", &mut p.stepover, "Edit 4-Axis Stepover");
                }
            });
            ui.add_space(4.0);
            item.collapsible_card_grid(
                ui,
                "rot4ax_adv_card",
                "Advanced Sampling & Tolerance",
                adv_non_default,
                |f| {
                    if matches!(p.tilt_mode, RotaryTiltMode::SurfaceNormalAutoTilt) {
                        f.set_tip("Multi-pass smoothing radius keeping simultaneous cross-axis Y/X and rotary motion chatter-free");
                        f.drag(
                            "Tilt Smoothing",
                            &mut p.tilt_smoothing_window,
                            0..=12,
                            0.2,
                            " cells",
                            "Edit 4-Axis Tilt Smoothing",
                        );
                    }
                    f.set_tip("Angular Drop-Cutter sampling resolution around the rotary axis");
                    f.angle_deg(
                        "Angular Sample",
                        &mut p.angular_sample_deg,
                        0.5,
                        15.0,
                        0.25,
                        "Edit 4-Axis Angular Sample",
                    );
                    f.set_tip("Axial Drop-Cutter sampling pitch along the rotary axis");
                    f.len(
                        "Axial Sample",
                        &mut p.axial_sample_step,
                        "Edit 4-Axis Axial Sample",
                    );
                    f.set_tip("Chord decimation tolerance keeping simultaneous G93 G-code smooth and compact");
                    f.len(
                        "Smoothing Tol",
                        &mut p.smoothing_tolerance,
                        "Edit 4-Axis Smoothing Tolerance",
                    );
                },
            );
        },
    );
}
