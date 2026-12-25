//! `chipcutter tools` — Tool library CRUD, cutting presets, Fusion 360 import,
//! speeds/feeds calculator, preset matching, and workpiece material catalog
//! (`list`, `inspect`, `add`, `edit`, `duplicate`, `remove`, `prune-unused`,
//! `sync-from-machine`, `preset add|delete`, `import-fusion`, `calc`, `match-preset`, `materials`).

mod args;
mod catalog;
mod crud;
mod geometry;
mod import_calc;
mod inspect;
mod presets;

pub use args::{
    ToolCommands, ToolPresetCommands, ToolsAddArgs, ToolsCalcArgs, ToolsDuplicateArgs,
    ToolsEditArgs, ToolsImportFusionArgs, ToolsInspectArgs, ToolsListArgs, ToolsMatchPresetArgs,
    ToolsMaterialsArgs, ToolsPresetAddArgs, ToolsPresetDeleteArgs, ToolsPruneUnusedArgs,
    ToolsRemoveArgs, ToolsSyncFromMachineArgs,
};
pub(crate) use catalog::{find_tool_in_global_catalog, load_cli_global_tool_catalog};
pub use crud::{
    run_tools_add, run_tools_duplicate, run_tools_edit, run_tools_list, run_tools_prune_unused,
    run_tools_remove, run_tools_sync_from_machine,
};
pub use import_calc::{
    run_tools_calc, run_tools_import_fusion, run_tools_match_preset, run_tools_materials,
};
pub use inspect::run_tools_inspect;
pub use presets::{run_tools_preset_add, run_tools_preset_delete};

use crate::io::CliExitCode;

#[inline(never)]
pub fn dispatch_tools(cmd: ToolCommands) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    match cmd {
        ToolCommands::List(args) => run_tools_list(*args),
        ToolCommands::Inspect(args) => run_tools_inspect(*args),
        ToolCommands::Add(args) => run_tools_add(*args),
        ToolCommands::Edit(args) => run_tools_edit(*args),
        ToolCommands::Duplicate(args) => run_tools_duplicate(*args),
        ToolCommands::Remove(args) => run_tools_remove(*args),
        ToolCommands::PruneUnused(args) => run_tools_prune_unused(*args),
        ToolCommands::SyncFromMachine(args) => run_tools_sync_from_machine(*args),
        ToolCommands::Preset { action } => match *action {
            ToolPresetCommands::Add(args) => run_tools_preset_add(*args),
            ToolPresetCommands::Delete(args) => run_tools_preset_delete(*args),
        },
        ToolCommands::AddPreset(args) => run_tools_preset_add(*args),
        ToolCommands::ImportFusion(args) => run_tools_import_fusion(*args),
        ToolCommands::Calc(args) => run_tools_calc(*args),
        ToolCommands::MatchPreset(args) => run_tools_match_preset(*args),
        ToolCommands::Materials(args) => run_tools_materials(*args),
    }
}
