//! **About ChipCutter** modal & centralized application version/build metadata (`08-ui-viewport.md`).

use chip_math::EvalContext;
use egui::Vec2;

use crate::{
    theme::ThemeTokens,
    widgets::{
        BadgeTone, IconKind, InspectorForm, ModalShell, badge_pill, copy_with_feedback_button,
        inline_icon, inspector_grid, modal_footer, static_card,
    },
};

/// Human-readable application name.
pub const APP_NAME: &str = "ChipCutter";

/// Workspace crate version sourced directly from `Cargo.toml`.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Package description sourced from `Cargo.toml`.
pub const APP_DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");

/// SPDX license expression sourced from `Cargo.toml`.
pub const APP_LICENSE: &str = env!("CARGO_PKG_LICENSE");

/// Upstream source repository URL sourced from `Cargo.toml`.
pub const APP_REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

const APP_ICON_PNG: &[u8] = include_bytes!("../../../../packaging/icons/chipcutter-256.png");

/// Returns `"Debug"` for debug builds and `"Release"` for optimized builds.
pub const fn build_profile() -> &'static str {
    if cfg!(debug_assertions) {
        "Debug"
    } else {
        "Release"
    }
}

/// Returns the target OS and CPU architecture string (e.g. `linux / x86_64`).
pub fn platform_label() -> String {
    format!("{} / {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Formats the desktop window title with the running application version and project name.
pub fn format_window_title(project_name: &str, is_dirty: bool) -> String {
    format!(
        "{APP_NAME} v{APP_VERSION} — {project_name}{}",
        if is_dirty { "*" } else { "" }
    )
}

/// Formats a plain-text version and environment summary suitable for clipboard copy / issue reports.
pub fn format_copy_summary(graphics_backend: Option<&str>) -> String {
    let gpu = graphics_backend.unwrap_or("wgpu");
    format!(
        "{APP_NAME} v{APP_VERSION} ({profile})\nPlatform: {platform}\nGraphics: {gpu}\nLicense: {APP_LICENSE}\nRepository: {APP_REPOSITORY}",
        profile = build_profile(),
        platform = platform_label(),
    )
}

/// Persistent UI state for the `Help → About ChipCutter…` modal.
#[derive(Default)]
pub struct AboutModalState {
    pub open: bool,
    icon_texture: Option<egui::TextureHandle>,
    icon_load_attempted: bool,
}

impl std::fmt::Debug for AboutModalState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AboutModalState")
            .field("open", &self.open)
            .field("icon_loaded", &self.icon_texture.is_some())
            .finish()
    }
}

impl AboutModalState {
    fn ensure_icon_texture(&mut self, ctx: &egui::Context) -> Option<&egui::TextureHandle> {
        if !self.icon_load_attempted {
            self.icon_load_attempted = true;
            if let Ok(img) =
                image::load_from_memory_with_format(APP_ICON_PNG, image::ImageFormat::Png)
            {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                let color_image = egui::ColorImage::from_rgba_unmultiplied(
                    [w as usize, h as usize],
                    rgba.as_raw(),
                );
                let handle = ctx.load_texture(
                    "chipcutter_about_app_icon",
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                self.icon_texture = Some(handle);
            }
        }
        self.icon_texture.as_ref()
    }
}

/// Renders the **About ChipCutter** modal displaying version, build, platform, and license details.
pub fn show_about_modal(
    ctx: &egui::Context,
    state: &mut AboutModalState,
    graphics_backend: Option<&str>,
) {
    if !state.open {
        return;
    }

    let mut keep_open = state.open;
    let mut close_clicked = false;
    let icon_id = state.ensure_icon_texture(ctx).map(egui::TextureHandle::id);
    let title = format!("About {APP_NAME}");
    let eval_ctx = EvalContext::default();

    let _ = ModalShell::new("chipcutter_about_modal", &title)
        .fixed_width(450.0)
        .resizable(false)
        .show(
            ctx,
            &mut keep_open,
            |ui| {
                let tok = ThemeTokens::from_ui(ui);

                ui.horizontal(|ui| {
                    if let Some(tex_id) = icon_id {
                        ui.image((tex_id, Vec2::splat(48.0)));
                    } else {
                        inline_icon(ui, IconKind::Sparkles, tok.accent, 36.0);
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.heading(APP_NAME);
                            badge_pill(ui, &format!("v{APP_VERSION}"), BadgeTone::Accent);
                        });
                        ui.weak(APP_DESCRIPTION);
                    });
                });

                ui.add_space(6.0);

                static_card(ui, Some("Version & Build Information"), |ui| {
                    inspector_grid(ui, "chipcutter_about_info_grid", |ui| {
                        let mut form =
                            InspectorForm::new(ui, "chipcutter_about_info_form", &eval_ctx);
                        form.row("Version", |ui| {
                            ui.colored_label(
                                tok.info_fg,
                                egui::RichText::new(format!("v{APP_VERSION}"))
                                    .monospace()
                                    .strong(),
                            );
                        });
                        form.value_row("Build", build_profile());
                        form.mono_row("Platform", platform_label());
                        form.value_row("Graphics", graphics_backend.unwrap_or("wgpu"));
                        form.value_row("License", APP_LICENSE);
                        form.row("Repository", |ui| {
                            ui.hyperlink(APP_REPOSITORY);
                        });
                    });
                });
            },
            |ui| {
                modal_footer(
                    ui,
                    |ui| {
                        copy_with_feedback_button(
                            ui,
                            "about_copy_version",
                            "Copy Version Info",
                            "Copy version, platform, and graphics info to clipboard",
                            || format_copy_summary(graphics_backend),
                        );
                    },
                    |ui| {
                        if ui
                            .button("Close")
                            .on_hover_text("Close the About ChipCutter dialog")
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    },
                );
            },
        );

    state.open = keep_open && !close_clicked;
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn app_version_matches_cargo_pkg_version_and_is_non_empty() {
        assert!(!APP_VERSION.is_empty());
        assert_eq!(APP_VERSION, env!("CARGO_PKG_VERSION"));
        assert!(APP_VERSION.contains('.'));
    }

    #[test]
    fn window_title_includes_version_and_dirty_marker() {
        let clean = format_window_title("Bracket", false);
        assert_eq!(clean, format!("ChipCutter v{APP_VERSION} — Bracket"));

        let dirty = format_window_title("Bracket", true);
        assert_eq!(dirty, format!("ChipCutter v{APP_VERSION} — Bracket*"));
    }

    #[test]
    fn copy_summary_includes_version_platform_and_graphics() {
        let summary = format_copy_summary(Some("Vulkan (Test GPU)"));
        assert!(summary.contains(&format!("ChipCutter v{APP_VERSION}")));
        assert!(summary.contains(&platform_label()));
        assert!(summary.contains("Vulkan (Test GPU)"));
        assert!(summary.contains(APP_LICENSE));
        assert!(summary.contains(APP_REPOSITORY));
    }

    #[test]
    fn embedded_app_icon_decodes_cleanly() {
        let img =
            image::load_from_memory_with_format(APP_ICON_PNG, image::ImageFormat::Png).unwrap();
        let rgba = img.to_rgba8();
        assert_eq!(rgba.dimensions(), (256, 256));
    }
}
