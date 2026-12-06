//! Static resources and parameterized resource templates (`specs/13-mcp-automation.md` §6).

use crate::protocol::{ResourceDefinition, ResourceTemplate};

pub const URI_PROJECT_MANIFEST: &str = "chipcutter://project/manifest";
pub const URI_PROJECT_SUMMARY: &str = "chipcutter://project/summary";
pub const URI_MATERIALS: &str = "chipcutter://materials";
pub const URI_MACHINES: &str = "chipcutter://machines";
pub const URI_POSTS: &str = "chipcutter://posts";
pub const URI_TOOLS_GLOBAL: &str = "chipcutter://tools/global";
pub const URI_SAMPLES: &str = "chipcutter://samples";
pub const URI_TEMPLATE_SETUP: &str = "chipcutter://setup/{setup_id}";
pub const URI_TEMPLATE_OPERATION: &str = "chipcutter://operation/{setup_id}/{op_id}";

/// Returns the 7 core static resources shared across headless and embedded GUI MCP servers.
#[must_use]
pub fn core_static_resources() -> Vec<ResourceDefinition> {
    vec![
        ResourceDefinition {
            uri: URI_PROJECT_MANIFEST.to_string(),
            name: "Active Project Manifest (.chip.toml)".to_string(),
            description: "Deterministic schema_version = 3 TOML manifest of the active ChipCutter project.".to_string(),
            mime_type: "application/toml".to_string(),
        },
        ResourceDefinition {
            uri: URI_PROJECT_SUMMARY.to_string(),
            name: "Active Project Summary".to_string(),
            description: "Normalized JSON summary of project metadata, machine, material, preset match counts, models, sketches, setups, operations, and fixtures.".to_string(),
            mime_type: "application/json".to_string(),
        },
        ResourceDefinition {
            uri: URI_MATERIALS.to_string(),
            name: "Workpiece Materials Catalog".to_string(),
            description: "All 13 built-in workpiece material profiles with surface-speed, chipload, specific cutting energy, and coolant defaults.".to_string(),
            mime_type: "application/json".to_string(),
        },
        ResourceDefinition {
            uri: URI_MACHINES.to_string(),
            name: "Available CNC Machines".to_string(),
            description: "Built-in read-only CNC machines plus discovered custom user .machine.toml profiles.".to_string(),
            mime_type: "application/json".to_string(),
        },
        ResourceDefinition {
            uri: URI_POSTS.to_string(),
            name: "Available Post-Processor Profiles".to_string(),
            description: "Built-in read-only post-processor profiles (GRBL, LinuxCNC, Carvera, etc.) plus custom user .post.toml profiles.".to_string(),
            mime_type: "application/json".to_string(),
        },
        ResourceDefinition {
            uri: URI_TOOLS_GLOBAL.to_string(),
            name: "Unified Global Tool Library".to_string(),
            description: "Aggregated read-only built-in cutters across all machines plus user custom global tools.".to_string(),
            mime_type: "application/json".to_string(),
        },
        ResourceDefinition {
            uri: URI_SAMPLES.to_string(),
            name: "Built-in Sample & Tutorial Catalog".to_string(),
            description: "All programmatic built-in ChipCutter demo and tutorial slugs, formats, and descriptions.".to_string(),
            mime_type: "application/json".to_string(),
        },
    ]
}

/// Returns the 2 parameterized resource templates shared across headless and embedded GUI MCP servers.
#[must_use]
pub fn core_resource_templates() -> Vec<ResourceTemplate> {
    vec![
        ResourceTemplate {
            uri_template: URI_TEMPLATE_SETUP.to_string(),
            name: "Setup Details".to_string(),
            description: "Detailed JSON inspection of a single clamping Setup (WCS, stock bounds, model pose, rotary, fixtures, and operation list).".to_string(),
            mime_type: "application/json".to_string(),
        },
        ResourceTemplate {
            uri_template: URI_TEMPLATE_OPERATION.to_string(),
            name: "Operation Details".to_string(),
            description: "Detailed JSON inspection of a single CAM operation inside a Setup (strategy params, heights, passes, tool, preset, selections).".to_string(),
            mime_type: "application/json".to_string(),
        },
    ]
}
