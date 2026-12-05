use std::collections::{BTreeMap, BTreeSet};

use chip_tools::{Tool, ToolId, ToolLibrary, default_starter_tool_library, starter_undercut_tools};

use crate::machine::{MachineDefinition, builtin_machine_definitions};

/// Aggregated global tool library combining all compiled-in read-only tools (starter shop
/// library, undercut starters, and every built-in machine's starter tools) with user-persisted
/// global tools, plus the active machine's preferred tool ID set.
#[derive(Debug, Clone, PartialEq)]
pub struct GlobalToolCatalog {
    pub library: ToolLibrary,
    pub user_tool_ids: BTreeSet<ToolId>,
    pub builtin_tool_ids: BTreeSet<ToolId>,
    pub preferred_tool_ids: BTreeSet<ToolId>,
}

impl GlobalToolCatalog {
    /// Returns `true` if `id` originates from the user's persisted global tool library.
    pub fn is_user_tool(&self, id: &ToolId) -> bool {
        self.user_tool_ids.contains(id)
    }

    /// Returns `true` if `id` belongs to the active machine's preferred starter tool set.
    pub fn is_preferred(&self, id: &ToolId) -> bool {
        self.preferred_tool_ids.contains(id)
    }

    /// Returns `true` if `id` is a compiled-in read-only built-in tool.
    pub fn is_builtin(&self, id: &ToolId) -> bool {
        self.builtin_tool_ids.contains(id)
    }

    /// Returns tools belonging to the active machine's preferred set in deterministic order.
    pub fn preferred_tools(&self) -> Vec<&Tool> {
        self.library
            .tools
            .iter()
            .filter(|t| self.preferred_tool_ids.contains(&t.id))
            .collect()
    }

    /// Returns all non-preferred global tools in deterministic order.
    pub fn other_tools(&self) -> Vec<&Tool> {
        self.library
            .tools
            .iter()
            .filter(|t| !self.preferred_tool_ids.contains(&t.id))
            .collect()
    }
}

/// Returns the deterministic set of all compiled-in read-only built-in [`ToolId`]s across the
/// starter shop library, undercut starter cutters, and every built-in machine definition.
pub fn builtin_global_tool_ids() -> BTreeSet<ToolId> {
    let mut ids = BTreeSet::new();
    for tool in default_starter_tool_library().tools {
        ids.insert(tool.id);
    }
    for tool in starter_undercut_tools() {
        ids.insert(tool.id);
    }
    for machine in builtin_machine_definitions() {
        for tool in machine.tools {
            ids.insert(tool.id);
        }
    }
    ids
}

/// Builds a deterministic [`GlobalToolCatalog`] aggregating:
/// 1. All compiled-in read-only built-in tools from `default_starter_tool_library()`,
///    `starter_undercut_tools()`, and every built-in [`MachineDefinition`]'s starter tools
///    (recorded in `builtin_tool_ids`; strictly read-only and never shadowed by user files per
///    `AGENTS.md` §2.8).
/// 2. All user-persisted global tools from `user_lib` whose [`ToolId`] does not collide with a
///    compiled-in built-in tool ID (recorded in `user_tool_ids`).
/// 3. Any non-colliding custom tools defined on custom user [`MachineDefinition`]s in `machines`
///    so every active machine's preferred tools always resolve inside `library`.
/// 4. The active machine's `preferred_tool_ids`:
///    - When `active_machine_id` is `Some(id)` (non-blank), matches `machines` case-insensitively
///      (empty set if not found).
///    - When `active_machine_id` is `None` (or blank), defaults to the first machine in `machines`
///      (or empty set when `machines` is empty).
pub fn build_global_tool_catalog(
    user_lib: Option<&ToolLibrary>,
    machines: &[MachineDefinition],
    active_machine_id: Option<&str>,
) -> GlobalToolCatalog {
    let mut tools_by_id: BTreeMap<ToolId, Tool> = BTreeMap::new();
    let mut builtin_tool_ids: BTreeSet<ToolId> = BTreeSet::new();
    let mut user_tool_ids: BTreeSet<ToolId> = BTreeSet::new();

    // 1. Collect all compiled-in read-only built-in tools first (strictly protected).
    let mut insert_builtin = |tool: Tool| {
        builtin_tool_ids.insert(tool.id.clone());
        tools_by_id.entry(tool.id.clone()).or_insert(tool);
    };

    for tool in default_starter_tool_library().tools {
        insert_builtin(tool);
    }
    for tool in starter_undercut_tools() {
        insert_builtin(tool);
    }
    for machine in builtin_machine_definitions() {
        for tool in machine.tools {
            insert_builtin(tool);
        }
    }
    for machine in machines.iter().filter(|m| m.is_builtin) {
        for tool in &machine.tools {
            insert_builtin(tool.clone());
        }
    }

    // 2. Merge user-persisted global tools (never shadowing read-only built-in IDs).
    if let Some(user) = user_lib {
        for tool in &user.tools {
            if builtin_tool_ids.contains(&tool.id) {
                continue;
            }
            user_tool_ids.insert(tool.id.clone());
            tools_by_id.insert(tool.id.clone(), tool.clone());
        }
    }

    // 3. Include any non-colliding custom tools from custom machines so preferred IDs resolve.
    for machine in machines.iter().filter(|m| !m.is_builtin) {
        for tool in &machine.tools {
            if builtin_tool_ids.contains(&tool.id) {
                continue;
            }
            tools_by_id
                .entry(tool.id.clone())
                .or_insert_with(|| tool.clone());
        }
    }

    // 4. Resolve active machine's preferred tool IDs.
    let active_machine = match active_machine_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(needle) => machines.iter().find(|m| m.id.eq_ignore_ascii_case(needle)),
        None => machines.first(),
    };
    let preferred_tool_ids = active_machine
        .map(MachineDefinition::preferred_tool_ids)
        .unwrap_or_default();

    let mut library = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "ChipCutter Global Tool Library".to_string(),
        tools: tools_by_id.into_values().collect(),
    };
    library.sort_deterministically();

    GlobalToolCatalog {
        library,
        user_tool_ids,
        builtin_tool_ids,
        preferred_tool_ids,
    }
}
