//! Compile-time discovered catalog of all Gherkin scenarios under `behavior/**/*.feature`.

include!(concat!(env!("OUT_DIR"), "/scenario_catalog.rs"));
