mod carvera;
mod generic;
mod milo;
mod voron_cascade;

use chip_tools::{
    ACETAL_DELRIN_ID, ACRYLIC_PMMA_ID, ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, BRASS_C360_ID,
    EPOXY_TOOLING_BOARD_ID, G10_CARBON_FIBER_ID, HARDWOOD_PLYWOOD_ID, MACHINABLE_WAX_ID,
};

pub(super) const MAT_ALUMINUM_6061_T6: (&str, &str) = (ALUMINUM_6061_T6_ID, "Aluminum 6061-T6");
pub(super) const MAT_ALUMINUM_6063_T5: (&str, &str) =
    (ALUMINUM_6063_T5_ID, "Aluminum 6063-T5 Extrusion");
pub(super) const MAT_BRASS_C360: (&str, &str) = (BRASS_C360_ID, "Brass C360 (Free-Machining)");
pub(super) const MAT_ACETAL_DELRIN: (&str, &str) = (ACETAL_DELRIN_ID, "Acetal / Delrin (POM)");
pub(super) const MAT_ACRYLIC_PMMA: (&str, &str) = (ACRYLIC_PMMA_ID, "Acrylic (PMMA)");
pub(super) const MAT_MACHINABLE_WAX: (&str, &str) = (MACHINABLE_WAX_ID, "Machinable Wax");
pub(super) const MAT_HARDWOOD_PLYWOOD: (&str, &str) =
    (HARDWOOD_PLYWOOD_ID, "Hardwood / Baltic Birch Plywood");
pub(super) const MAT_G10_CARBON_FIBER: (&str, &str) =
    (G10_CARBON_FIBER_ID, "G10 / FR4 / Carbon Fiber");
pub(super) const MAT_EPOXY_TOOLING_BOARD: (&str, &str) =
    (EPOXY_TOOLING_BOARD_ID, "Epoxy / Tooling Board");

pub use carvera::{
    builtin_carvera_air_machine, builtin_carvera_machine, builtin_carvera_z1_machine,
};
pub use generic::builtin_generic_machine;
pub use milo::{builtin_milo_1_5_machine, builtin_milo_2_0_machine};
pub use voron_cascade::builtin_voron_cascade_machine;

/// Built-in read-only machine ID for the Millennium Machines Milo v1.5 (LDO Kit).
pub const MILO_1_5_MACHINE_ID: &str = "milo-1.5";

/// Built-in read-only machine ID for the Millennium Machines Milo v2.0.
pub const MILO_2_0_MACHINE_ID: &str = "milo-2.0";

/// Built-in read-only machine ID for the Voron Cascade.
pub const VORON_CASCADE_MACHINE_ID: &str = "voron-cascade";

/// Built-in read-only machine ID for the Makera Carvera (original ATC).
pub const CARVERA_MACHINE_ID: &str = "carvera";

/// Built-in read-only machine ID for the Makera Carvera Air.
pub const CARVERA_AIR_MACHINE_ID: &str = "carvera-air";

/// Built-in read-only machine ID for the Makera Carvera Z1.
pub const CARVERA_Z1_MACHINE_ID: &str = "carvera-z1";
