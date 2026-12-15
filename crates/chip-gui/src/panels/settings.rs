//! Unified **Application Settings** modal (`prefs.toml`-backed) consolidating infrequently changed
//! Appearance, Viewport Navigation, Simulation Engine/Resolution/Skinning, Machine Defaults,
//! and opt-in Embedded MCP Server configuration.

use chip_machines::MachineDefinition;
use chip_math::DisplayUnit;
use chip_mcp::{HttpServerConfig, SecurityValidationError, generate_bearer_token};
use chip_sim::{ActiveSimBackendInfo, SimComputeBackendChoice, SimEngineKind, SimResolution};
use egui::{CornerRadius, Stroke};

use crate::{
    app::{GuiMcpStatus, GuiMcpTelemetry, McpLaunchOverride, format_mcp_client_config_json},
    camera::{MousePreset, OrbitMode},
    prefs::UserPreferences,
    theme::{AppTheme, ThemeTokens},
    widgets::{
        INPUT_COL_WIDTH, ModalShell, grid_row, inspector_grid, modal_body_height, modal_footer,
        section_card, split_pane_layout,
    },
};

const SETTINGS_COMBO_W: f32 = INPUT_COL_WIDTH + 116.0;
const APPLICATION_SETTINGS_WINDOW_ID: &str = "chipcutter_application_settings_modal";

/// Category sections in the Settings sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    General,
    Viewport,
    Simulation,
    Machine,
    McpServer,
}

impl SettingsSection {
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Viewport,
        Self::Simulation,
        Self::Machine,
        Self::McpServer,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General & Appearance",
            Self::Viewport => "Viewport & Navigation",
            Self::Simulation => "Simulation",
            Self::Machine => "Machine Defaults",
            Self::McpServer => "MCP Server",
        }
    }
}

/// Listen-scope preset selector in `SettingsSection::McpServer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum McpListenScope {
    LocalhostOnly,
    NetworkAll,
    CustomIp,
}

impl McpListenScope {
    const ALL: [Self; 3] = [Self::LocalhostOnly, Self::NetworkAll, Self::CustomIp];

    const fn label(self) -> &'static str {
        match self {
            Self::LocalhostOnly => "Localhost Only (127.0.0.1)",
            Self::NetworkAll => "Network (0.0.0.0)",
            Self::CustomIp => "Custom IP",
        }
    }

    fn from_host(host: &str, custom_selected: bool) -> Self {
        if custom_selected {
            return Self::CustomIp;
        }
        match host.trim() {
            "" | "127.0.0.1" | "localhost" => Self::LocalhostOnly,
            "0.0.0.0" => Self::NetworkAll,
            _ => Self::CustomIp,
        }
    }
}

/// Persistent UI state for the Settings window.
#[derive(Debug, Default)]
pub struct SettingsModalState {
    pub open: bool,
    pub active_section: SettingsSection,
    pub mcp_show_token: bool,
    pub mcp_custom_ip_selected: bool,
    pub mcp_copied_json: bool,
    pub mcp_saved_settings: bool,
}

impl SettingsModalState {
    pub fn open_section(&mut self, section: SettingsSection) {
        self.active_section = section;
        self.open = true;
    }
}

/// Mutable & read-only references provided to [`show_settings_modal`].
pub struct SettingsModalCtx<'a> {
    pub theme: AppTheme,
    pub project_units: DisplayUnit,
    pub prefs: &'a mut UserPreferences,
    pub mouse_preset: &'a mut MousePreset,
    pub orbit_mode: &'a mut OrbitMode,
    pub orthographic: bool,
    pub show_z_planes: &'a mut bool,
    pub show_all_setup_toolpaths: &'a mut bool,
    pub show_grid: &'a mut bool,
    pub sim_engine: &'a mut SimEngineKind,
    pub sim_resolution: &'a mut SimResolution,
    pub sim_backend: &'a mut SimComputeBackendChoice,
    pub sim_mesh_skinning: &'a mut bool,
    pub gpu_adapter_info: Option<&'a ActiveSimBackendInfo>,
    pub machines: &'a [MachineDefinition],
    pub mcp_telemetry: &'a GuiMcpTelemetry,
    pub mcp_launch_override: Option<&'a McpLaunchOverride>,
}

/// Explicit lifecycle/persistence actions emitted by `SettingsSection::McpServer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpSettingsAction {
    /// Start the embedded MCP server (or restart with updated settings if already running) and persist settings.
    StartOrRestart,
    /// Stop the running embedded MCP server.
    Stop,
    /// Persist bind host, port, and bearer token to `prefs.toml` without starting the server.
    SaveSettings,
}

/// Side-effect actions emitted by [`show_settings_modal`] back to `ChipCutterApp`.
#[derive(Debug, Default)]
pub struct SettingsModalActions {
    pub theme_changed: Option<AppTheme>,
    pub project_units_changed: Option<DisplayUnit>,
    pub orbit_mode_changed: Option<OrbitMode>,
    pub projection_changed: Option<bool>,
    pub reset_workspace_layout: bool,
    pub sim_rerun_requested: bool,
    pub sim_skinning_changed: bool,
    pub open_machine_manager: bool,
    pub mcp_action: Option<McpSettingsAction>,
}

/// Renders the unified **Application Settings** dialog when `state.open == true`.
pub fn show_settings_modal(
    ctx: &egui::Context,
    state: &mut SettingsModalState,
    mut sctx: SettingsModalCtx<'_>,
) -> SettingsModalActions {
    let mut actions = SettingsModalActions::default();
    if !state.open {
        return actions;
    }

    let tok = ThemeTokens::for_theme(sctx.theme);
    let mut keep_open = state.open;
    let mut close_clicked = false;

    let _ = ModalShell::new(APPLICATION_SETTINGS_WINDOW_ID, "Application Settings")
        .default_size([760.0, 520.0])
        .min_size([680.0, 440.0])
        .resizable(true)
        .show(
            ctx,
            &mut keep_open,
            |ui| {
                let total_w = ui.available_width().max(660.0);
                let body_h = modal_body_height(ui, 300.0);
                let current_section = state.active_section;
                let picked_section = ui
                    .allocate_ui_with_layout(
                        egui::vec2(total_w, body_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            let rail_w = 184.0_f32;
                            let inner_rail_w = (rail_w - 24.0).max(120.0);
                            let inner_rail_h = (body_h - 14.0).max(200.0);
                            let (picked, ()) = split_pane_layout(
                                ui,
                                ("settings_split", current_section as u8),
                                rail_w,
                                300.0,
                                |ui| {
                                    let mut next_sec = None;
                                    egui::Frame::NONE
                                        .fill(tok.panel_bg)
                                        .stroke(Stroke::new(1.0, tok.border))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(egui::Margin::same(6))
                                        .show(ui, |ui| {
                                            ui.set_min_width(inner_rail_w);
                                            ui.set_max_width(inner_rail_w);
                                            ui.set_min_height(inner_rail_h);
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            for section in SettingsSection::ALL {
                                                let selected = current_section == section;
                                                if ui
                                                    .add_sized(
                                                        [inner_rail_w, 28.0],
                                                        egui::Button::selectable(
                                                            selected,
                                                            section.label(),
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    next_sec = Some(section);
                                                }
                                            }
                                        });
                                    next_sec
                                },
                                |ui| match current_section {
                                    SettingsSection::General => {
                                        show_general_section(ui, &mut sctx, &mut actions);
                                    }
                                    SettingsSection::Viewport => {
                                        show_viewport_section(ui, &tok, &mut sctx, &mut actions);
                                    }
                                    SettingsSection::Simulation => {
                                        show_simulation_section(ui, &tok, &mut sctx, &mut actions);
                                    }
                                    SettingsSection::Machine => {
                                        show_machine_section(ui, &tok, &mut sctx, &mut actions);
                                    }
                                    SettingsSection::McpServer => {
                                        show_mcp_server_section(
                                            ui,
                                            &tok,
                                            state,
                                            &mut sctx,
                                            &mut actions,
                                        );
                                    }
                                },
                            );
                            picked
                        },
                    )
                    .inner;
                if let Some(sec) = picked_section {
                    state.active_section = sec;
                }
            },
            |ui| {
                modal_footer(
                    ui,
                    |_| {},
                    |ui| {
                        if ui
                            .button("Close")
                            .on_hover_text("Close Application Settings")
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    },
                );
            },
        );

    state.open = keep_open && !close_clicked;
    actions
}

fn show_general_section(
    ui: &mut egui::Ui,
    sctx: &mut SettingsModalCtx<'_>,
    actions: &mut SettingsModalActions,
) {
    section_card(
        ui,
        "settings_appearance_card",
        "Appearance & Theme",
        true,
        |ui| {
            inspector_grid(ui, "settings_appearance_grid", |ui| {
                grid_row(
                    ui,
                    "Workspace Theme",
                    Some("Switch between Studio Dark and high-contrast Daylight Light palettes"),
                    |ui| {
                        let mut chosen = sctx.theme;
                        egui::ComboBox::from_id_salt("settings_theme_cb")
                            .width(SETTINGS_COMBO_W)
                            .selected_text(chosen.label())
                            .show_ui(ui, |ui| {
                                for t in AppTheme::ALL {
                                    ui.selectable_value(&mut chosen, t, t.label());
                                }
                            });
                        if chosen != sctx.theme {
                            actions.theme_changed = Some(chosen);
                        }
                    },
                );
                grid_row(
                    ui,
                    "Startup Screen",
                    Some(
                        "Show the Welcome & Quick-Start overlay when launching with no file argument",
                    ),
                    |ui| {
                        ui.checkbox(
                            &mut sctx.prefs.show_welcome_on_startup,
                            "Show Welcome Gallery on startup",
                        );
                    },
                );
                grid_row(
                    ui,
                    "Workspace Layout",
                    Some(
                        "Restore default Browser, Viewport, Inspector, and Bottom Dock pane shares",
                    ),
                    |ui| {
                        if ui
                            .button("Reset Default Workspace Layout")
                            .on_hover_text("Restore default panel docking sizes and tab positions")
                            .clicked()
                        {
                            actions.reset_workspace_layout = true;
                        }
                    },
                );
            });
        },
    );

    ui.add_space(6.0);

    section_card(ui, "settings_units_card", "Display Units", true, |ui| {
        inspector_grid(ui, "settings_units_grid", |ui| {
            grid_row(
                ui,
                "Current Project Units",
                Some(
                    "Display lengths and feedrates for the currently open project (stored internally in mm)",
                ),
                |ui| {
                    let mut u_sel = sctx.project_units;
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut u_sel,
                            DisplayUnit::Millimeter,
                            "Millimeters (mm)",
                        );
                        ui.selectable_value(&mut u_sel, DisplayUnit::Inch, "Inches (in)");
                    });
                    if u_sel != sctx.project_units {
                        actions.project_units_changed = Some(u_sel);
                    }
                },
            );
            grid_row(
                ui,
                "Default for New Projects",
                Some("Preferred display unit applied when creating a new blank project"),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut sctx.prefs.default_units,
                            DisplayUnit::Millimeter,
                            "Millimeters (mm)",
                        );
                        ui.selectable_value(
                            &mut sctx.prefs.default_units,
                            DisplayUnit::Inch,
                            "Inches (in)",
                        );
                    });
                },
            );
        });
    });
}

fn show_viewport_section(
    ui: &mut egui::Ui,
    tok: &ThemeTokens,
    sctx: &mut SettingsModalCtx<'_>,
    actions: &mut SettingsModalActions,
) {
    section_card(
        ui,
        "settings_nav_card",
        "3D Navigation & Camera",
        true,
        |ui| {
            inspector_grid(ui, "settings_nav_grid", |ui| {
                grid_row(
                    ui,
                    "Mouse Preset",
                    Some("Choose CAD/CAM mouse orbit, pan, and zoom bindings"),
                    |ui| {
                        egui::ComboBox::from_id_salt("settings_mouse_preset_cb")
                            .width(SETTINGS_COMBO_W)
                            .selected_text(sctx.mouse_preset.label())
                            .show_ui(ui, |ui| {
                                for preset in MousePreset::ALL {
                                    ui.selectable_value(sctx.mouse_preset, preset, preset.label());
                                }
                            });
                    },
                );
                grid_row(
                    ui,
                    "Orbit Mode",
                    Some(
                        "Keep world +Z upright (Turntable) or allow free 3-axis trackball rotation",
                    ),
                    |ui| {
                        let mut om = *sctx.orbit_mode;
                        egui::ComboBox::from_id_salt("settings_orbit_mode_cb")
                            .width(SETTINGS_COMBO_W)
                            .selected_text(om.label())
                            .show_ui(ui, |ui| {
                                for mode in [OrbitMode::TurntableZUp, OrbitMode::FreeTrackball] {
                                    ui.selectable_value(&mut om, mode, mode.label());
                                }
                            });
                        if om != *sctx.orbit_mode {
                            actions.orbit_mode_changed = Some(om);
                        }
                    },
                );
                grid_row(
                    ui,
                    "Camera Projection",
                    Some(
                        "Parallel orthographic projection or perspective foreshortening (Shortcut: P)",
                    ),
                    |ui| {
                        let mut ortho = sctx.orthographic;
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut ortho, true, "Orthographic");
                            ui.selectable_value(&mut ortho, false, "Perspective");
                        });
                        if ortho != sctx.orthographic {
                            actions.projection_changed = Some(ortho);
                        }
                    },
                );
            });
            ui.add_space(4.0);
            let hint = match *sctx.mouse_preset {
                MousePreset::Fusion360 => {
                    "Fusion 360: Shift+Middle Orbit · Middle Pan · Scroll Zoom"
                }
                MousePreset::SolidWorks => {
                    "SolidWorks: Middle Orbit · Ctrl+Middle Pan · Scroll Zoom"
                }
                MousePreset::FreeCadBlender => {
                    "FreeCAD / Blender: Middle Orbit · Shift+Middle Pan · Scroll Zoom"
                }
            };
            ui.label(egui::RichText::new(hint).small().color(tok.text_muted));
        },
    );

    ui.add_space(6.0);

    section_card(
        ui,
        "settings_vp_overlays_card",
        "Viewport Display Defaults",
        true,
        |ui| {
            ui.checkbox(
            sctx.show_all_setup_toolpaths,
            "Show all visible operations in active Setup",
        )
        .on_hover_text(
            "When checked, render toolpaths for every visible operation in the active Setup; when unchecked, show only the selected operation",
        );
            ui.checkbox(sctx.show_grid, "Show active Setup WCS XY reference grid")
                .on_hover_text(
                    "Display the coordinate reference grid on the active Setup's Z = 0 plane",
                );
            ui.checkbox(
                sctx.show_z_planes,
                "Show Z-height planes when editing Heights tab",
            )
            .on_hover_text("Render translucent Clearance, Retract, Top, and Bottom Z planes");
            ui.checkbox(
                &mut sctx.prefs.auto_rotate_indexed_op,
                "Auto-rotate workpiece to active Indexed 3+1 angle",
            )
            .on_hover_text(
                "Automatically rotate the displayed 3D model, raw setup stock, chuck jaws, Z planes, and boundary preview to the selected Indexed 3+1 operation's index angle",
            );
        },
    );
}

fn show_simulation_section(
    ui: &mut egui::Ui,
    tok: &ThemeTokens,
    sctx: &mut SettingsModalCtx<'_>,
    actions: &mut SettingsModalActions,
) {
    section_card(
        ui,
        "settings_sim_engine_card",
        "Simulation Engine & Detail Level",
        true,
        |ui| {
            let prev_engine = *sctx.sim_engine;
            let prev_res = *sctx.sim_resolution;
            let prev_backend = *sctx.sim_backend;
            let prev_skinning = *sctx.sim_mesh_skinning;

            inspector_grid(ui, "settings_sim_grid", |ui| {
                grid_row(
                    ui,
                    "Simulation Engine",
                    Some(
                        "Tri-Dexel models full 3D overhangs/undercuts and 2-sided carryover; Heightmap is fastest for 2.5D top-down cuts",
                    ),
                    |ui| {
                        egui::ComboBox::from_id_salt("settings_sim_engine_cb")
                            .width(SETTINGS_COMBO_W)
                            .selected_text(sctx.sim_engine.label())
                            .show_ui(ui, |ui| {
                                for eng in SimEngineKind::ALL {
                                    ui.selectable_value(sctx.sim_engine, eng, eng.label())
                                        .on_hover_text(
                                            crate::panels::simulation::sim_engine_description(eng),
                                        );
                                }
                            });
                    },
                );
                let active_eng = *sctx.sim_engine;
                grid_row(
                    ui,
                    "Detail Level",
                    Some(
                        "Volumetric grid resolution (higher detail yields sharper edges and tighter error metrology)",
                    ),
                    |ui| {
                        egui::ComboBox::from_id_salt("settings_sim_res_cb")
                            .width(SETTINGS_COMBO_W)
                            .selected_text(
                                crate::panels::simulation::sim_resolution_label_for_engine(
                                    *sctx.sim_resolution,
                                    active_eng,
                                ),
                            )
                            .show_ui(ui, |ui| {
                                for r in SimResolution::ALL {
                                    ui.selectable_value(
                                        sctx.sim_resolution,
                                        r,
                                        crate::panels::simulation::sim_resolution_label_for_engine(
                                            r, active_eng,
                                        ),
                                    )
                                    .on_hover_text(
                                        crate::panels::simulation::sim_resolution_description_for_engine(
                                            r, active_eng,
                                        ),
                                    );
                                }
                            });
                    },
                );
                grid_row(
                    ui,
                    "Compute Backend",
                    Some("Choose GPU compute (wgpu) or exact CPU + Rayon execution"),
                    |ui| {
                        let backend_label = |c: SimComputeBackendChoice| match c {
                            SimComputeBackendChoice::Auto => "Auto (GPU with CPU fallback)",
                            SimComputeBackendChoice::Gpu => "GPU (Compute)",
                            SimComputeBackendChoice::Cpu => "CPU (Exact)",
                        };
                        egui::ComboBox::from_id_salt("settings_sim_backend_cb")
                            .width(SETTINGS_COMBO_W)
                            .selected_text(backend_label(*sctx.sim_backend))
                            .show_ui(ui, |ui| {
                                for c in SimComputeBackendChoice::ALL {
                                    ui.selectable_value(sctx.sim_backend, c, backend_label(c));
                                }
                            });
                    },
                );
                grid_row(
                    ui,
                    "Surface Display",
                    Some(
                        "Apply crease-preserving mesh skinning to show smoother curved surfaces while keeping 90° edges sharp",
                    ),
                    |ui| {
                        ui.checkbox(
                            sctx.sim_mesh_skinning,
                            "Smooth Skinned Surfaces (Mesh Skinning)",
                        )
                        .on_hover_text(
                            "Visually relaxes smooth curved/helical simulation surfaces and interpolates crease-aware vertex normals. Strictly visual — never alters volumetric gouge or error metrology.",
                        );
                    },
                );
            });

            if *sctx.sim_engine != prev_engine
                || *sctx.sim_resolution != prev_res
                || *sctx.sim_backend != prev_backend
            {
                actions.sim_rerun_requested = true;
            }
            if *sctx.sim_mesh_skinning != prev_skinning {
                actions.sim_skinning_changed = true;
            }

            ui.add_space(6.0);
            let adapter_line = if let Some(info) = sctx.gpu_adapter_info {
                format!(
                    "Detected GPU adapter: {} ({})",
                    info.adapter_name, info.backend_api
                )
            } else {
                "Detected GPU adapter: none (CPU + Rayon fallback active)".to_string()
            };
            ui.label(
                egui::RichText::new(adapter_line)
                    .small()
                    .color(tok.text_muted),
            );
            ui.label(
                egui::RichText::new(format!(
                    "Active detail: {}",
                    crate::panels::simulation::sim_resolution_description_for_engine(
                        *sctx.sim_resolution,
                        *sctx.sim_engine
                    )
                ))
                .small()
                .color(tok.text_muted),
            );
        },
    );
}

fn show_machine_section(
    ui: &mut egui::Ui,
    tok: &ThemeTokens,
    sctx: &mut SettingsModalCtx<'_>,
    actions: &mut SettingsModalActions,
) {
    section_card(
        ui,
        "settings_machine_card",
        "Default CNC Machine",
        true,
        |ui| {
            let current_machine = sctx
                .machines
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(&sctx.prefs.default_machine_id))
                .or_else(|| sctx.machines.first());

            inspector_grid(ui, "settings_machine_grid", |ui| {
                grid_row(
                    ui,
                    "Default Machine",
                    Some(
                        "Target CNC machine profile assigned automatically to newly created projects",
                    ),
                    |ui| {
                        let selected_label = current_machine
                            .map_or(sctx.prefs.default_machine_id.as_str(), |m| m.name.as_str());
                        egui::ComboBox::from_id_salt("settings_default_machine_cb")
                            .width(SETTINGS_COMBO_W)
                            .selected_text(selected_label)
                            .show_ui(ui, |ui| {
                                for m in sctx.machines {
                                    let tag = if m.is_builtin {
                                        "[Built-In]"
                                    } else {
                                        "[Custom]"
                                    };
                                    ui.selectable_value(
                                        &mut sctx.prefs.default_machine_id,
                                        m.id.clone(),
                                        format!("{} {}", m.name, tag),
                                    );
                                }
                            });
                    },
                );
            });

            if let Some(m) = current_machine {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "Travel {:.0}×{:.0}×{:.0} mm · {:.0}–{:.0} RPM · {} tools · Post: {}",
                        m.travel_mm.x_mm,
                        m.travel_mm.y_mm,
                        m.travel_mm.z_mm,
                        m.spindle.min_rpm,
                        m.spindle.max_rpm,
                        m.tools.len(),
                        m.default_post_profile
                    ))
                    .small()
                    .color(tok.text_muted),
                );
            }

            ui.add_space(6.0);
            if ui
                .button("Open Machine Manager…")
                .on_hover_text(
                    "Inspect, clone, edit, import, or export CNC machine profiles and their tool libraries",
                )
                .clicked()
            {
                actions.open_machine_manager = true;
            }
        },
    );
}

fn build_mcp_http_config(prefs: &UserPreferences) -> HttpServerConfig {
    let normalized_token = prefs
        .mcp_auth_token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    HttpServerConfig {
        host: prefs.mcp_bind_host.clone(),
        port: prefs.mcp_port,
        auth_token: normalized_token,
        ..HttpServerConfig::default()
    }
}

fn show_mcp_server_section(
    ui: &mut egui::Ui,
    tok: &ThemeTokens,
    state: &mut SettingsModalState,
    sctx: &mut SettingsModalCtx<'_>,
    actions: &mut SettingsModalActions,
) {
    let is_running = matches!(sctx.mcp_telemetry.status, GuiMcpStatus::Running { .. });

    section_card(
        ui,
        "settings_mcp_config_card",
        "Embedded MCP Server",
        true,
        |ui| {
            if let Some(ov) = sctx.mcp_launch_override {
                egui::Frame::NONE
                    .fill(tok.info_bg)
                    .stroke(Stroke::new(1.0, tok.info_border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "[INFO] CLI launch override active for this session ({}:{}). Preferences below are persisted separately.",
                                ov.host, ov.port
                            ))
                            .small()
                            .color(tok.info_fg),
                        );
                    });
                ui.add_space(6.0);
            }

            inspector_grid(ui, "settings_mcp_config_grid", |ui| {
                let current_scope = McpListenScope::from_host(
                    &sctx.prefs.mcp_bind_host,
                    state.mcp_custom_ip_selected,
                );
                let mut next_scope = current_scope;
                grid_row(
                    ui,
                    "Listen Scope",
                    Some(
                        "Localhost Only (127.0.0.1) is recommended. Network (0.0.0.0) or custom non-loopback IP requires a bearer token.",
                    ),
                    |ui| {
                        egui::ComboBox::from_id_salt("settings_mcp_scope_cb")
                            .width(SETTINGS_COMBO_W)
                            .selected_text(next_scope.label())
                            .show_ui(ui, |ui| {
                                for scope in McpListenScope::ALL {
                                    ui.selectable_value(&mut next_scope, scope, scope.label());
                                }
                            });
                    },
                );
                if next_scope != current_scope {
                    match next_scope {
                        McpListenScope::LocalhostOnly => {
                            sctx.prefs.mcp_bind_host = chip_mcp::DEFAULT_HTTP_HOST.to_string();
                            state.mcp_custom_ip_selected = false;
                        }
                        McpListenScope::NetworkAll => {
                            sctx.prefs.mcp_bind_host = "0.0.0.0".to_string();
                            state.mcp_custom_ip_selected = false;
                        }
                        McpListenScope::CustomIp => {
                            state.mcp_custom_ip_selected = true;
                        }
                    }
                    state.mcp_copied_json = false;
                    state.mcp_saved_settings = false;
                }

                if next_scope == McpListenScope::CustomIp {
                    grid_row(
                        ui,
                        "Custom Bind IP",
                        Some(
                            "Explicit IPv4 or IPv6 interface address (e.g. 127.0.0.1, ::1, 192.168.1.25).",
                        ),
                        |ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut sctx.prefs.mcp_bind_host)
                                        .desired_width(SETTINGS_COMBO_W)
                                        .hint_text("127.0.0.1"),
                                )
                                .changed()
                            {
                                state.mcp_copied_json = false;
                                state.mcp_saved_settings = false;
                            }
                        },
                    );
                }

                grid_row(
                    ui,
                    "HTTP Port",
                    Some("Configurable TCP port for Streamable HTTP POST /mcp (default 7843)."),
                    |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::DragValue::new(&mut sctx.prefs.mcp_port)
                                        .range(1024..=65535)
                                        .speed(1),
                                )
                                .changed()
                            {
                                state.mcp_copied_json = false;
                                state.mcp_saved_settings = false;
                            }
                            ui.label(
                                egui::RichText::new("(default 7843)")
                                    .small()
                                    .color(tok.text_muted),
                            );
                            ui.add_space(10.0);
                            if ui
                                .checkbox(&mut sctx.prefs.mcp_read_only, "Read-Only Mode")
                                .on_hover_text(
                                    "When enabled, connected MCP agents can inspect the workspace and capture viewports, while modifying edits, undo/redo, generation, and simulation are refused.",
                                )
                                .changed()
                            {
                                state.mcp_saved_settings = false;
                            }
                        });
                    },
                );

                grid_row(
                    ui,
                    "Bearer Token",
                    Some(
                        "Optional on localhost; mandatory when listening on Network (0.0.0.0) or any non-loopback IP. Saved with 0600 permissions on Unix.",
                    ),
                    |ui| {
                        let mut token_buf = sctx.prefs.mcp_auth_token.clone().unwrap_or_default();
                        let te = egui::TextEdit::singleline(&mut token_buf)
                            .desired_width(172.0)
                            .password(!state.mcp_show_token)
                            .hint_text("optional on localhost");
                        if ui.add(te).changed() {
                            let trimmed = token_buf.trim().to_string();
                            sctx.prefs.mcp_auth_token = if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed)
                            };
                            state.mcp_copied_json = false;
                            state.mcp_saved_settings = false;
                        }
                    },
                );

                grid_row(ui, "Token Actions", None, |ui| {
                    ui.horizontal(|ui| {
                        let show_lbl = if state.mcp_show_token { "Hide" } else { "Show" };
                        if ui.button(show_lbl).clicked() {
                            state.mcp_show_token = !state.mcp_show_token;
                        }
                        if ui
                            .button("Generate Token")
                            .on_hover_text("Generate a 256-bit random bearer token")
                            .clicked()
                        {
                            sctx.prefs.mcp_auth_token = Some(generate_bearer_token());
                            state.mcp_copied_json = false;
                            state.mcp_saved_settings = false;
                        }
                        if ui
                            .button("Clear")
                            .on_hover_text("Clear the configured bearer token")
                            .clicked()
                        {
                            sctx.prefs.mcp_auth_token = None;
                            state.mcp_copied_json = false;
                            state.mcp_saved_settings = false;
                        }
                    });
                });
            });

            // Re-evaluate validation after any token/scope/port edit this frame.
            let mut fresh_cfg = build_mcp_http_config(sctx.prefs);
            let mut fresh_validation = fresh_cfg.validate();

            if let Err(err) = &fresh_validation {
                ui.add_space(6.0);
                let is_non_loopback_missing_tok = matches!(
                    err,
                    SecurityValidationError::NonLoopbackRequiresToken { .. }
                );
                let (bg, border, fg) = if is_non_loopback_missing_tok {
                    (tok.warn_bg, tok.warn_border, tok.warn_fg)
                } else {
                    (tok.error_bg, tok.error_border, tok.error_fg)
                };
                let mut generated_now = false;
                egui::Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        if is_non_loopback_missing_tok {
                            ui.label(
                                egui::RichText::new(
                                    "[!] Network bind requires a non-empty bearer token before starting.",
                                )
                                .small()
                                .color(fg),
                            );
                            ui.add_space(4.0);
                            if ui.button("Generate Token Now").clicked() {
                                sctx.prefs.mcp_auth_token = Some(generate_bearer_token());
                                state.mcp_copied_json = false;
                                state.mcp_saved_settings = false;
                                generated_now = true;
                            }
                        } else {
                            ui.label(
                                egui::RichText::new(format!("[ERR] {err}"))
                                    .small()
                                    .color(fg),
                            );
                        }
                    });
                if generated_now {
                    fresh_cfg = build_mcp_http_config(sctx.prefs);
                    fresh_validation = fresh_cfg.validate();
                }
            }

            ui.add_space(6.0);
            let can_start = fresh_validation.is_ok();
            let config_differs_from_running =
                is_running && sctx.mcp_telemetry.active_config.as_ref() != Some(&fresh_cfg);
            ui.horizontal(|ui| {
                if is_running {
                    if ui
                        .button("Stop Server")
                        .on_hover_text("Stop the running embedded MCP HTTP server")
                        .clicked()
                    {
                        actions.mcp_action = Some(McpSettingsAction::Stop);
                        state.mcp_saved_settings = false;
                    }
                    if config_differs_from_running {
                        if ui
                            .add_enabled(can_start, egui::Button::new("Apply & Restart"))
                            .on_hover_text(
                                "Restart the embedded MCP HTTP server with updated host, port, and token settings",
                            )
                            .clicked()
                        {
                            actions.mcp_action = Some(McpSettingsAction::StartOrRestart);
                            state.mcp_saved_settings = false;
                        }
                        if !can_start {
                            ui.label(
                                egui::RichText::new("Resolve warning above to restart.")
                                    .small()
                                    .color(tok.text_muted),
                            );
                        }
                    }
                } else {
                    if ui
                        .add_enabled(can_start, egui::Button::new("Start Server"))
                        .on_hover_text(
                            "Start the embedded MCP HTTP server with the configured host, port, and token",
                        )
                        .clicked()
                    {
                        actions.mcp_action = Some(McpSettingsAction::StartOrRestart);
                        state.mcp_saved_settings = false;
                    }
                    if ui
                        .button("Save Settings")
                        .on_hover_text(
                            "Save bind host, port, and bearer token to prefs.toml without starting the server",
                        )
                        .clicked()
                    {
                        actions.mcp_action = Some(McpSettingsAction::SaveSettings);
                        state.mcp_saved_settings = true;
                    }
                    if !can_start {
                        ui.label(
                            egui::RichText::new("Resolve warning above to start.")
                                .small()
                                .color(tok.text_muted),
                        );
                    } else if state.mcp_saved_settings {
                        ui.label(
                            egui::RichText::new("[Saved]")
                                .small()
                                .color(tok.clean_fg),
                        );
                    }
                }
            });
        },
    );

    ui.add_space(6.0);

    let active_host_port = match &sctx.mcp_telemetry.status {
        GuiMcpStatus::Running { bound_addr, .. } => {
            (bound_addr.ip().to_string(), bound_addr.port())
        }
        _ => (sctx.prefs.mcp_bind_host.clone(), sctx.prefs.mcp_port),
    };
    let copy_token = sctx
        .mcp_launch_override
        .and_then(|o| o.auth_token.as_deref())
        .or(sctx.prefs.mcp_auth_token.as_deref());

    section_card(
        ui,
        "settings_mcp_status_card",
        "Status, Client Config, & Activity",
        true,
        |ui| {
            match &sctx.mcp_telemetry.status {
                GuiMcpStatus::Stopped => {
                    ui.label(
                        egui::RichText::new(
                            "Status: Stopped (click Start Server above or the MCP pill in the status bar)",
                        )
                        .color(tok.text_secondary),
                    );
                }
                GuiMcpStatus::Running {
                    endpoint_url,
                    requires_bearer_auth,
                    is_network_bind,
                    ..
                } => {
                    let scope_note = if *is_network_bind {
                        "Network bind, Bearer auth required"
                    } else if *requires_bearer_auth {
                        "Loopback only, Bearer auth required"
                    } else {
                        "Loopback only"
                    };
                    egui::Frame::NONE
                        .fill(tok.clean_bg)
                        .stroke(Stroke::new(1.0, tok.clean_border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "[OK] Running on {endpoint_url} ({scope_note})"
                                ))
                                .small()
                                .color(tok.clean_fg),
                            );
                        });
                }
                GuiMcpStatus::Error(err) => {
                    egui::Frame::NONE
                        .fill(tok.error_bg)
                        .stroke(Stroke::new(1.0, tok.error_border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(format!("[ERR] {err}"))
                                    .small()
                                    .color(tok.error_fg),
                            );
                        });
                }
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .button("Copy MCP Client JSON")
                    .on_hover_text(
                        "Copy a ready-to-paste Streamable HTTP MCP client config snippet to the clipboard",
                    )
                    .clicked()
                {
                    let snippet = format_mcp_client_config_json(
                        &active_host_port.0,
                        active_host_port.1,
                        copy_token,
                    );
                    ui.ctx().copy_text(snippet);
                    state.mcp_copied_json = true;
                }
                if state.mcp_copied_json {
                    ui.label(
                        egui::RichText::new("[Copied]")
                            .small()
                            .color(tok.clean_fg),
                    );
                }
            });

            ui.add_space(6.0);
            let connected_count = sctx.mcp_telemetry.sessions.active_count;
            let connected_color = if connected_count > 0 {
                tok.info_fg
            } else {
                tok.text_muted
            };
            ui.label(
                egui::RichText::new(format!("Connected Agents: {connected_count}"))
                    .small()
                    .color(connected_color),
            );
            if !sctx.mcp_telemetry.sessions.sessions.is_empty() {
                ui.add_space(4.0);
                egui::Frame::NONE
                    .fill(tok.code_bg)
                    .stroke(Stroke::new(1.0, tok.border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        for session in sctx.mcp_telemetry.sessions.sessions.iter().take(6) {
                            let label = session.display_name_with_version();
                            let active_tool = match &session.in_flight_tool {
                                Some(tool) => format!(" [running {tool}]"),
                                None => String::new(),
                            };
                            ui.label(
                                egui::RichText::new(format!(
                                    "- {label} ({} reqs, {} tools){active_tool}",
                                    session.request_count, session.tool_call_count
                                ))
                                .small()
                                .monospace()
                                .color(tok.text_secondary),
                            );
                        }
                        let hidden = sctx.mcp_telemetry.sessions.sessions.len().saturating_sub(6);
                        if hidden > 0 {
                            ui.label(
                                egui::RichText::new(format!(
                                    "... and {hidden} more connected agent(s)"
                                ))
                                .small()
                                .color(tok.text_muted),
                            );
                        }
                    });
            }

            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!(
                    "Tool calls served: {}",
                    sctx.mcp_telemetry.total_calls
                ))
                .small()
                .color(tok.text_muted),
            );

            if !sctx.mcp_telemetry.recent_calls.is_empty() {
                ui.add_space(4.0);
                egui::Frame::NONE
                    .fill(tok.code_bg)
                    .stroke(Stroke::new(1.0, tok.border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        for entry in sctx.mcp_telemetry.recent_calls.iter().take(10) {
                            let tag = if entry.ok { "[OK]" } else { "[ERR]" };
                            let color = if entry.ok {
                                tok.text_secondary
                            } else {
                                tok.error_fg
                            };
                            ui.label(
                                egui::RichText::new(format!(
                                    "#{} {} {} ({} ms)",
                                    entry.seq, tag, entry.tool_name, entry.elapsed_ms
                                ))
                                .small()
                                .monospace()
                                .color(color),
                            );
                        }
                    });
            }
        },
    );

    ui.add_space(6.0);

    section_card(
        ui,
        "settings_mcp_connect_guide_card",
        "How to Connect an AI Client",
        false,
        |ui| {
            let live_json =
                format_mcp_client_config_json(&active_host_port.0, active_host_port.1, copy_token);

            ui.label(
                egui::RichText::new(
                    "1. Choose Listen Scope (generate a Bearer Token if using Network mode) and click Start Server above (or click the MCP pill in the bottom status bar).",
                )
                .small()
                .color(tok.text_secondary),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "2. Click Copy MCP Client JSON above (or copy from the live preview below):",
                )
                .small()
                .color(tok.text_secondary),
            );
            ui.add_space(4.0);

            egui::Frame::NONE
                .fill(tok.code_bg)
                .stroke(Stroke::new(1.0, tok.border))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(120.0));
                    egui::ScrollArea::horizontal()
                        .id_salt("settings_mcp_live_json_scroll")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&live_json)
                                        .small()
                                        .monospace()
                                        .color(tok.text_primary),
                                )
                                .selectable(true)
                                .extend(),
                            );
                        });
                });

            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "3. Paste into your AI client's MCP configuration file (or run its CLI add command) and reload/restart MCP in your client:",
                )
                .small()
                .color(tok.text_secondary),
            );
            ui.add_space(4.0);

            let client_entries: [(&str, &str); 6] = [
                (
                    "Antigravity",
                    "~/.gemini/config/mcp_config.json (global) or <project>/.agents/plugins/<name>/mcp_config.json (workspace-scoped)",
                ),
                (
                    "Cursor",
                    "~/.cursor/mcp.json (global) or <project>/.cursor/mcp.json (workspace-scoped)",
                ),
                (
                    "VS Code",
                    ".vscode/mcp.json (uses top-level \"servers\" key instead of \"mcpServers\")",
                ),
                (
                    "Claude Code",
                    "claude mcp add --transport http chipcutter-gui <url> (plus --header \"Authorization: Bearer <token>\" when token is set)",
                ),
                ("Claude Desktop", "claude_desktop_config.json"),
                (
                    "Codex",
                    "~/.codex/config.toml ([mcp_servers.chipcutter-gui])",
                ),
            ];
            for (client, detail) in client_entries {
                append_mcp_client_guide_row(ui, tok, client, detail);
            }

            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "Note: ChipCutter starts with Embedded MCP stopped by default. When ChipCutter is closed or Embedded MCP is stopped, nothing listens on the port and offline clients do not inject tools. See docs/mcp-and-agents.md for standalone chipcutter mcp (stdio) setup.",
                )
                .small()
                .color(tok.text_muted),
            );
        },
    );
}

fn append_mcp_client_guide_row(ui: &mut egui::Ui, tok: &ThemeTokens, client: &str, detail: &str) {
    let mut job = egui::text::LayoutJob::default();
    let label_font = egui::TextStyle::Small.resolve(ui.style());
    let mono_font = egui::FontId::monospace(label_font.size);
    job.append(
        &format!("- {client}: "),
        0.0,
        egui::TextFormat {
            font_id: label_font,
            color: tok.text_primary,
            ..Default::default()
        },
    );
    job.append(
        detail,
        0.0,
        egui::TextFormat {
            font_id: mono_font,
            color: tok.text_secondary,
            ..Default::default()
        },
    );
    ui.add(egui::Label::new(job).wrap());
}

#[cfg(test)]
mod tests {
    use chip_math::DisplayUnit;
    use chip_mcp::HttpServerConfig;
    use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};

    use super::{
        McpSettingsAction, SettingsModalCtx, SettingsModalState, SettingsSection,
        show_settings_modal,
    };
    use crate::{
        app::{GuiMcpStatus, GuiMcpTelemetry},
        camera::{MousePreset, OrbitMode},
        prefs::UserPreferences,
        theme::AppTheme,
    };

    const BANNED_EXOTIC_GLYPHS: &[char] = &['☑', '☐', '▾', '▸', '↳', '✓'];

    fn collect_text_shapes(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
        let mut out = Vec::new();
        for cs in shapes {
            collect_shape_text(&cs.shape, cs.clip_rect, &mut out);
        }
        out
    }

    fn collect_shape_text(
        shape: &egui::Shape,
        clip: egui::Rect,
        out: &mut Vec<(String, egui::Rect)>,
    ) {
        match shape {
            egui::Shape::Text(ts) => {
                let rect = ts.visual_bounding_rect().intersect(clip);
                out.push((ts.galley.text().to_string(), rect));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_shape_text(s, clip, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn settings_modal_renders_visible_controls_in_all_five_sections() {
        let machines = chip_machines::builtin_machine_definitions();
        let telemetry = GuiMcpTelemetry::default();
        let expected = [
            (SettingsSection::General, "Workspace Theme"),
            (SettingsSection::Viewport, "Mouse Preset"),
            (
                SettingsSection::Simulation,
                "Smooth Skinned Surfaces (Mesh Skinning)",
            ),
            (SettingsSection::Machine, "Default Machine"),
            (SettingsSection::McpServer, "Start Server"),
        ];

        for (section, needle) in expected {
            let ctx = egui::Context::default();
            let mut state = SettingsModalState::default();
            state.open_section(section);

            let mut prefs = UserPreferences::default();
            let mut mouse_preset = MousePreset::Fusion360;
            let mut orbit_mode = OrbitMode::TurntableZUp;
            let mut show_z_planes = true;
            let mut show_all_setup_toolpaths = true;
            let mut show_grid = true;
            let mut sim_engine = SimEngineKind::TriDexel;
            let mut sim_resolution = SimResolution::Standard;
            let mut sim_backend = SimComputeBackendChoice::Auto;
            let mut sim_mesh_skinning = true;

            let mut last_shapes = Vec::new();
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::Vec2::new(1280.0, 800.0),
                    )),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let _ = show_settings_modal(
                        ui.ctx(),
                        &mut state,
                        SettingsModalCtx {
                            theme: AppTheme::Dark,
                            project_units: DisplayUnit::Millimeter,
                            prefs: &mut prefs,
                            mouse_preset: &mut mouse_preset,
                            orbit_mode: &mut orbit_mode,
                            orthographic: true,
                            show_z_planes: &mut show_z_planes,
                            show_all_setup_toolpaths: &mut show_all_setup_toolpaths,
                            show_grid: &mut show_grid,
                            sim_engine: &mut sim_engine,
                            sim_resolution: &mut sim_resolution,
                            sim_backend: &mut sim_backend,
                            sim_mesh_skinning: &mut sim_mesh_skinning,
                            gpu_adapter_info: None,
                            machines: &machines,
                            mcp_telemetry: &telemetry,
                            mcp_launch_override: None,
                        },
                    );
                });
                out.textures_delta.clear();
                last_shapes = out.shapes;
            }

            let texts = collect_text_shapes(&last_shapes);
            assert!(
                texts
                    .iter()
                    .any(|(t, r)| t.contains(needle) && r.width() > 20.0 && r.height() > 5.0),
                "section {section:?} must render visible control containing '{needle}'; found: {:?}",
                texts.iter().map(|(t, r)| (t, r.size())).collect::<Vec<_>>()
            );
            assert!(
                texts.iter().any(|(t, _)| t == "Application Settings"),
                "dialog title must be 'Application Settings'"
            );
            if section == SettingsSection::McpServer {
                assert!(
                    !texts
                        .iter()
                        .any(|(t, _)| t.contains("Enable Embedded MCP Server")),
                    "MCP Server settings must no longer render an Enable/Disable checkbox"
                );
            }
            for (t, _) in &texts {
                for banned in BANNED_EXOTIC_GLYPHS {
                    assert!(
                        !t.contains(*banned),
                        "section {section:?} rendered banned exotic glyph '{banned}' in '{t}'"
                    );
                }
            }
        }
    }

    #[test]
    #[allow(clippy::expect_used)]
    fn application_settings_window_opens_full_width_with_zero_creep_for_30_frames() {
        let machines = chip_machines::builtin_machine_definitions();
        let win_id = egui::Id::unique(super::APPLICATION_SETTINGS_WINDOW_ID);
        let running_localhost_telemetry = GuiMcpTelemetry {
            status: GuiMcpStatus::Running {
                bound_addr: std::net::SocketAddr::from(([127, 0, 0, 1], 7843)),
                endpoint_url: "http://127.0.0.1:7843/mcp".to_string(),
                requires_bearer_auth: false,
                is_network_bind: false,
            },
            active_config: Some(HttpServerConfig::loopback(7843)),
            total_calls: 0,
            recent_calls: Default::default(),
            sessions: Default::default(),
        };
        let now = std::time::Instant::now();
        let running_connected_telemetry = GuiMcpTelemetry {
            sessions: chip_mcp::McpSessionsSnapshot {
                active_count: 1,
                sessions: vec![chip_mcp::McpSessionInfo {
                    session_id: "chipmcp-1234567890abcdef12345678".to_string(),
                    client_name: "Antigravity".to_string(),
                    client_version: Some("1.0.0".to_string()),
                    connected_at: now,
                    last_activity_at: now,
                    request_count: 3,
                    tool_call_count: 1,
                    in_flight_tool: Some("project_info".to_string()),
                }],
                next_expiry_in: Some(std::time::Duration::from_secs(120)),
                stateless_request_count: 0,
            },
            ..running_localhost_telemetry.clone()
        };

        for theme in AppTheme::ALL {
            for section in SettingsSection::ALL {
                let variants: Vec<(&str, UserPreferences, GuiMcpTelemetry, bool)> = if section
                    == SettingsSection::McpServer
                {
                    vec![
                        (
                            "localhost_stopped_collapsed",
                            UserPreferences::default(),
                            GuiMcpTelemetry::default(),
                            false,
                        ),
                        (
                            "network_warning_stopped",
                            UserPreferences {
                                mcp_bind_host: "0.0.0.0".to_string(),
                                mcp_port: 7843,
                                mcp_auth_token: None,
                                ..UserPreferences::default()
                            },
                            GuiMcpTelemetry::default(),
                            false,
                        ),
                        (
                            "running_matching_config",
                            UserPreferences::default(),
                            running_localhost_telemetry.clone(),
                            false,
                        ),
                        (
                            "running_connected_agents",
                            UserPreferences::default(),
                            running_connected_telemetry.clone(),
                            false,
                        ),
                        (
                            "running_edited_port",
                            UserPreferences {
                                mcp_port: 7855,
                                ..UserPreferences::default()
                            },
                            running_localhost_telemetry.clone(),
                            false,
                        ),
                        (
                            "localhost_guide_expanded",
                            UserPreferences::default(),
                            GuiMcpTelemetry::default(),
                            true,
                        ),
                        (
                            "network_token_guide_expanded",
                            UserPreferences {
                                mcp_bind_host: "0.0.0.0".to_string(),
                                mcp_port: 7849,
                                mcp_auth_token: Some(
                                    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                                        .to_string(),
                                ),
                                ..UserPreferences::default()
                            },
                            GuiMcpTelemetry::default(),
                            true,
                        ),
                    ]
                } else {
                    vec![(
                        "default",
                        UserPreferences::default(),
                        GuiMcpTelemetry::default(),
                        false,
                    )]
                };

                for (variant_name, mut prefs, telemetry, expand_connect_guide) in variants {
                    let ctx = egui::Context::default();
                    crate::theme::apply_theme(&ctx, theme);
                    let mut state = SettingsModalState::default();
                    state.open_section(section);

                    let mut mouse_preset = MousePreset::Fusion360;
                    let mut orbit_mode = OrbitMode::TurntableZUp;
                    let mut show_z_planes = true;
                    let mut show_all_setup_toolpaths = true;
                    let mut show_grid = true;
                    let mut sim_engine = SimEngineKind::TriDexel;
                    let mut sim_resolution = SimResolution::Standard;
                    let mut sim_backend = SimComputeBackendChoice::Auto;
                    let mut sim_mesh_skinning = true;

                    let mut run_frame = |time_s: f64, events: Vec<egui::Event>| {
                        let input = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::Vec2::new(1400.0, 900.0),
                            )),
                            time: Some(time_s),
                            events,
                            ..Default::default()
                        };
                        let mut out = ctx.run_ui(input, |ui| {
                            let _ = show_settings_modal(
                                ui.ctx(),
                                &mut state,
                                SettingsModalCtx {
                                    theme,
                                    project_units: DisplayUnit::Millimeter,
                                    prefs: &mut prefs,
                                    mouse_preset: &mut mouse_preset,
                                    orbit_mode: &mut orbit_mode,
                                    orthographic: true,
                                    show_z_planes: &mut show_z_planes,
                                    show_all_setup_toolpaths: &mut show_all_setup_toolpaths,
                                    show_grid: &mut show_grid,
                                    sim_engine: &mut sim_engine,
                                    sim_resolution: &mut sim_resolution,
                                    sim_backend: &mut sim_backend,
                                    sim_mesh_skinning: &mut sim_mesh_skinning,
                                    gpu_adapter_info: None,
                                    machines: &machines,
                                    mcp_telemetry: &telemetry,
                                    mcp_launch_override: None,
                                },
                            );
                        });
                        out.textures_delta.clear();
                        let rect = ctx
                            .memory(|m| m.area_rect(win_id))
                            .expect("Application Settings window rect must exist");
                        (out.shapes, rect)
                    };

                    if expand_connect_guide {
                        let _ = run_frame(0.0, Vec::new());
                        let (seed_shapes, _) = run_frame(0.016, Vec::new());
                        let seed_texts = collect_text_shapes(&seed_shapes);
                        let (_, header_rect) = seed_texts
                            .iter()
                            .find(|(t, _)| t == "How to Connect an AI Client")
                            .expect(
                                "How to Connect an AI Client card header must render in MCP Server settings",
                            );
                        let click_pos = header_rect.center();
                        let _ = run_frame(
                            0.032,
                            vec![
                                egui::Event::PointerMoved(click_pos),
                                egui::Event::PointerButton {
                                    pos: click_pos,
                                    button: egui::PointerButton::Primary,
                                    pressed: true,
                                    modifiers: egui::Modifiers::NONE,
                                },
                            ],
                        );
                        let _ = run_frame(
                            0.048,
                            vec![
                                egui::Event::PointerMoved(click_pos),
                                egui::Event::PointerButton {
                                    pos: click_pos,
                                    button: egui::PointerButton::Primary,
                                    pressed: false,
                                    modifiers: egui::Modifiers::NONE,
                                },
                            ],
                        );
                    }

                    let mut rects = Vec::new();
                    let mut collected_texts: Vec<(String, egui::Rect)> = Vec::new();
                    let time_offset = if expand_connect_guide { 0.064 } else { 0.0 };
                    for frame in 0..30 {
                        let (shapes, rect) =
                            run_frame(time_offset + frame as f64 * 0.016, Vec::new());
                        if frame == 29 {
                            collected_texts.extend(collect_text_shapes(&shapes));
                        }
                        rects.push(rect);
                    }

                    if expand_connect_guide {
                        let scroll_pos =
                            egui::pos2(rects[29].right() - 120.0, rects[29].center().y);
                        for step in 0..6 {
                            let (shapes, rect) = run_frame(
                                time_offset + (30 + step) as f64 * 0.016,
                                vec![
                                    egui::Event::PointerMoved(scroll_pos),
                                    egui::Event::MouseWheel {
                                        unit: egui::MouseWheelUnit::Point,
                                        delta: egui::vec2(0.0, -140.0),
                                        phase: egui::TouchPhase::Move,
                                        source: egui::MouseWheelSource::Unknown,
                                        modifiers: egui::Modifiers::NONE,
                                    },
                                ],
                            );
                            collected_texts.extend(collect_text_shapes(&shapes));
                            rects.push(rect);
                        }
                    }

                    if section == SettingsSection::McpServer {
                        if variant_name == "localhost_stopped_collapsed" || expand_connect_guide {
                            assert!(
                                collected_texts
                                    .iter()
                                    .any(|(t, _)| t == "How to Connect an AI Client"),
                                "theme {theme:?} variant {variant_name}: missing 'How to Connect an AI Client' card header"
                            );
                        }
                        assert!(
                            !collected_texts
                                .iter()
                                .any(|(t, _)| t.contains("Enable Embedded MCP Server")),
                            "theme {theme:?} variant {variant_name}: obsolete Enable checkbox must not render"
                        );
                        for (t, _) in &collected_texts {
                            for banned in BANNED_EXOTIC_GLYPHS {
                                assert!(
                                    !t.contains(*banned),
                                    "theme {theme:?} variant {variant_name}: banned glyph '{banned}' in '{t}'"
                                );
                            }
                            let is_egui_password_mask =
                                !t.is_empty() && t.chars().all(|c| c == '\u{2022}');
                            assert!(
                                t.is_ascii() || is_egui_password_mask,
                                "theme {theme:?} variant {variant_name}: MCP Server section must render plain ASCII only, got '{t}'"
                            );
                        }
                        if variant_name == "localhost_stopped_collapsed" {
                            assert!(
                                collected_texts.iter().any(|(t, _)| t == "Start Server"),
                                "theme {theme:?}: stopped state must show Start Server button"
                            );
                            assert!(
                                collected_texts.iter().any(|(t, _)| t == "Save Settings"),
                                "theme {theme:?}: stopped state must show Save Settings button"
                            );
                        }
                        if variant_name == "network_warning_stopped" {
                            assert!(
                                collected_texts
                                    .iter()
                                    .any(|(t, _)| t.contains("requires a non-empty bearer token")),
                                "theme {theme:?}: network_warning_stopped state must show mandatory bearer-token warning banner"
                            );
                        }
                        if variant_name == "running_matching_config" {
                            assert!(
                                collected_texts.iter().any(|(t, _)| t == "Stop Server"),
                                "theme {theme:?}: running state must show Stop Server button"
                            );
                            assert!(
                                !collected_texts.iter().any(|(t, _)| t == "Apply & Restart"),
                                "theme {theme:?}: unchanged running config should not show Apply & Restart"
                            );
                        }
                        if variant_name == "running_edited_port" {
                            assert!(
                                collected_texts.iter().any(|(t, _)| t == "Stop Server"),
                                "theme {theme:?}: edited running state must show Stop Server button"
                            );
                            assert!(
                                collected_texts.iter().any(|(t, _)| t == "Apply & Restart"),
                                "theme {theme:?}: edited running state must show Apply & Restart button"
                            );
                        }
                        if expand_connect_guide {
                            let combined: String = collected_texts
                                .iter()
                                .map(|(t, _)| t.as_str())
                                .collect::<Vec<_>>()
                                .join("\n");
                            for required in [
                                "1. Choose Listen Scope",
                                "click Start Server above",
                                "2. Click Copy MCP Client JSON",
                                "chipcutter-gui",
                                "3. Paste into your AI client's MCP configuration file",
                                "~/.gemini/config/mcp_config.json",
                                ".agents/plugins/<name>/mcp_config.json",
                                "~/.cursor/mcp.json",
                                ".vscode/mcp.json",
                                "claude mcp add --transport http chipcutter-gui",
                                "claude_desktop_config.json",
                                "~/.codex/config.toml",
                                "docs/mcp-and-agents.md",
                            ] {
                                assert!(
                                    combined.contains(required),
                                    "theme {theme:?} variant {variant_name}: expanded connect guide missing '{required}'"
                                );
                            }
                            if variant_name == "localhost_guide_expanded" {
                                assert!(
                                    combined.contains("http://127.0.0.1:7843/mcp"),
                                    "theme {theme:?} variant {variant_name}: live preview must show localhost URL"
                                );
                            } else if variant_name == "network_token_guide_expanded" {
                                assert!(
                                    combined.contains("http://<this-machine-ip>:7849/mcp"),
                                    "theme {theme:?} variant {variant_name}: live preview must show network URL with custom port"
                                );
                                assert!(
                                    combined.contains("Bearer 0123456789abcdef"),
                                    "theme {theme:?} variant {variant_name}: live preview must include live bearer token"
                                );
                            }
                        }
                    }

                    assert!(
                        rects[0].width() >= 720.0,
                        "theme {theme:?} section {section:?} ({variant_name}): Frame 1 Application Settings window must open at full width (>= 720 px), got {:.1} px",
                        rects[0].width()
                    );
                    let base_w = rects[1].width();
                    let base_h = rects[1].height();
                    for (idx, r) in rects.iter().enumerate().skip(2) {
                        assert!(
                            (r.width() - base_w).abs() <= 1.0 && (r.height() - base_h).abs() <= 1.0,
                            "theme {theme:?} section {section:?} ({variant_name}): Application Settings window crept on frame {}: ({:.2}, {:.2}) vs frame 2 ({:.2}, {:.2})",
                            idx + 1,
                            r.width(),
                            r.height(),
                            base_w,
                            base_h
                        );
                    }
                }
            }
        }
    }

    #[test]
    #[allow(clippy::expect_used)]
    fn mcp_settings_start_stop_restart_save_and_network_gate_actions() {
        let machines = chip_machines::builtin_machine_definitions();

        let click_button = |prefs: &mut UserPreferences,
                            telemetry: &GuiMcpTelemetry,
                            label: &str|
         -> Option<McpSettingsAction> {
            let ctx = egui::Context::default();
            let mut state = SettingsModalState::default();
            state.open_section(SettingsSection::McpServer);
            let mut mouse_preset = MousePreset::Fusion360;
            let mut orbit_mode = OrbitMode::TurntableZUp;
            let mut show_z_planes = true;
            let mut show_all_setup_toolpaths = true;
            let mut show_grid = true;
            let mut sim_engine = SimEngineKind::TriDexel;
            let mut sim_resolution = SimResolution::Standard;
            let mut sim_backend = SimComputeBackendChoice::Auto;
            let mut sim_mesh_skinning = true;

            let mut run = |t: f64, events: Vec<egui::Event>| {
                let mut action = None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::Vec2::new(1400.0, 900.0),
                        )),
                        time: Some(t),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let acts = show_settings_modal(
                            ui.ctx(),
                            &mut state,
                            SettingsModalCtx {
                                theme: AppTheme::Dark,
                                project_units: DisplayUnit::Millimeter,
                                prefs,
                                mouse_preset: &mut mouse_preset,
                                orbit_mode: &mut orbit_mode,
                                orthographic: true,
                                show_z_planes: &mut show_z_planes,
                                show_all_setup_toolpaths: &mut show_all_setup_toolpaths,
                                show_grid: &mut show_grid,
                                sim_engine: &mut sim_engine,
                                sim_resolution: &mut sim_resolution,
                                sim_backend: &mut sim_backend,
                                sim_mesh_skinning: &mut sim_mesh_skinning,
                                gpu_adapter_info: None,
                                machines: &machines,
                                mcp_telemetry: telemetry,
                                mcp_launch_override: None,
                            },
                        );
                        action = acts.mcp_action;
                    },
                );
                out.textures_delta.clear();
                (collect_text_shapes(&out.shapes), action)
            };

            let _ = run(0.0, Vec::new());
            let (texts, _) = run(0.05, Vec::new());
            let btn_pos = texts
                .iter()
                .find(|(t, _)| t == label)
                .unwrap_or_else(|| panic!("expected button '{label}' to render"))
                .1
                .center();
            let _ = run(
                0.10,
                vec![
                    egui::Event::PointerMoved(btn_pos),
                    egui::Event::PointerButton {
                        pos: btn_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            let (_, action) = run(
                0.15,
                vec![
                    egui::Event::PointerMoved(btn_pos),
                    egui::Event::PointerButton {
                        pos: btn_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            action
        };

        // 1. Stopped + localhost -> Start Server & Save Settings both work.
        let mut local_prefs = UserPreferences::default();
        let stopped = GuiMcpTelemetry::default();
        assert_eq!(
            click_button(&mut local_prefs, &stopped, "Start Server"),
            Some(McpSettingsAction::StartOrRestart)
        );
        assert_eq!(
            click_button(&mut local_prefs, &stopped, "Save Settings"),
            Some(McpSettingsAction::SaveSettings)
        );

        // 2. Stopped + network without bearer token -> Start Server is disabled; Save Settings works.
        let mut net_no_tok = UserPreferences {
            mcp_bind_host: "0.0.0.0".to_string(),
            mcp_port: 7843,
            mcp_auth_token: None,
            ..UserPreferences::default()
        };
        assert_eq!(
            click_button(&mut net_no_tok, &stopped, "Start Server"),
            None,
            "Start Server must be disabled when network bind lacks a bearer token"
        );
        assert_eq!(
            click_button(&mut net_no_tok, &stopped, "Save Settings"),
            Some(McpSettingsAction::SaveSettings)
        );

        // 3. Running + matching config -> Stop Server emits Stop.
        let running = GuiMcpTelemetry {
            status: GuiMcpStatus::Running {
                bound_addr: std::net::SocketAddr::from(([127, 0, 0, 1], 7843)),
                endpoint_url: "http://127.0.0.1:7843/mcp".to_string(),
                requires_bearer_auth: false,
                is_network_bind: false,
            },
            active_config: Some(HttpServerConfig::loopback(7843)),
            total_calls: 0,
            recent_calls: Default::default(),
            sessions: Default::default(),
        };
        assert_eq!(
            click_button(&mut local_prefs, &running, "Stop Server"),
            Some(McpSettingsAction::Stop)
        );

        // 4. Running + edited port -> Apply & Restart emits StartOrRestart.
        let mut edited_port = UserPreferences {
            mcp_port: 7899,
            ..UserPreferences::default()
        };
        assert_eq!(
            click_button(&mut edited_port, &running, "Apply & Restart"),
            Some(McpSettingsAction::StartOrRestart)
        );

        // 5. Running + edited to network without token -> Apply & Restart disabled, Stop still works.
        assert_eq!(
            click_button(&mut net_no_tok, &running, "Apply & Restart"),
            None,
            "Apply & Restart must be disabled when network bind lacks a bearer token"
        );
        assert_eq!(
            click_button(&mut net_no_tok, &running, "Stop Server"),
            Some(McpSettingsAction::Stop)
        );
    }
}
