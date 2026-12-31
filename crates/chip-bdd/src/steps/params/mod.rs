//! Closed-set [`StepParam`] domain enums for parameterized BDD step templates
//! (`equivalence-class value discipline` & `the reusable step-library rule`).
//!
//! Every enum implements [`StepParam`] explicitly via [`define_step_param!`] with a finite,
//! verified `VARIANTS` table so both `StepRegistry::validate_templates()` and static tooling
//! (`scripts/update_progression.py`) can extract and validate every token deterministically.

/// Defines one or more closed-set [`crate::template::StepParam`] domain enums from a concise
/// `Variant => "kebab-case-slug"` (plus optional `| "alias"` tokens) table, generating
/// `#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]`, `as_str(&self)`, and
/// `impl crate::template::StepParam`.
macro_rules! define_step_param {
    (
        $(
            $(#[$meta:meta])*
            $vis:vis enum $name:ident {
                $(
                    $(#[$vmeta:meta])*
                    $variant:ident => $primary:literal $( | $alias:literal )*
                ),+ $(,)?
            }
        )+
    ) => {
        $(
            $(#[$meta])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
            $vis enum $name {
                $(
                    $(#[$vmeta])*
                    $variant,
                )+
            }

            impl $name {
                /// Returns the canonical primary `kebab-case` slug for this variant.
                #[allow(dead_code)]
                #[must_use]
                pub const fn as_str(self) -> &'static str {
                    match self {
                        $(Self::$variant => $primary,)+
                    }
                }
            }

            impl $crate::template::StepParam for $name {
                const TYPE_NAME: &'static str = stringify!($name);
                const VARIANTS: &'static [&'static str] = &[
                    $($primary, $($alias,)*)+
                ];

                fn parse(token: &str) -> Option<Self> {
                    match token {
                        $($primary $(| $alias)* => Some(Self::$variant),)+
                        _ => None,
                    }
                }
            }
        )+
    };
}

mod cad_cam_post;
mod cam_strategies_and_cutters;
mod cli_mcp_authoring;
mod cli_mcp_surface;
mod codec_sim_stock;
mod command_parity_and_faults;
mod contextual;
mod gui_mcp;
mod gui_workspace_panels;
mod nesting_parity_and_queries;
mod setups_sim;
mod tier3_cam_project_tools;
mod tier3_sketch_cad_gui;
mod tier3_wave2;
mod workholding_catalog;

use crate::registry::StepRegistry;

pub use cad_cam_post::*;
pub use cam_strategies_and_cutters::*;
pub use cli_mcp_authoring::*;
pub use cli_mcp_surface::*;
pub use codec_sim_stock::*;
pub use command_parity_and_faults::*;
pub use contextual::*;
pub use gui_mcp::*;
pub use gui_workspace_panels::*;
pub use nesting_parity_and_queries::*;
pub use setups_sim::*;
pub use tier3_cam_project_tools::*;
pub use tier3_sketch_cad_gui::*;
pub use tier3_wave2::*;
pub use workholding_catalog::*;

/// Registers every closed-set [`StepParam`] domain enum on `reg`.
pub fn register_all(reg: &mut StepRegistry) {
    cad_cam_post::register(reg);
    cam_strategies_and_cutters::register(reg);
    cli_mcp_authoring::register(reg);
    cli_mcp_surface::register(reg);
    codec_sim_stock::register(reg);
    command_parity_and_faults::register(reg);
    contextual::register(reg);
    gui_mcp::register(reg);
    gui_workspace_panels::register(reg);
    nesting_parity_and_queries::register(reg);
    setups_sim::register(reg);
    tier3_cam_project_tools::register(reg);
    tier3_sketch_cad_gui::register(reg);
    tier3_wave2::register(reg);
    workholding_catalog::register(reg);
}
