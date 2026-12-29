//! Canonical serializable JSON report DTOs (`chip-project::reports`).
//!
//! Shared single source of truth across `chip-cli`, `chip-mcp`, `chip-gui`, and `chip-bdd` for
//! toolpath generation summaries, CL-data export bundles, verified G-code build summaries,
//! machinability advisor fix reports, standalone G-code backplot verification reports, and
//! single-/multi-setup volumetric simulation reports.

pub mod advisor;
pub mod build;
pub mod cl_export;
pub mod generate;
pub mod simulation;
pub mod verify_gcode;

#[cfg(test)]
mod tests;

pub use advisor::{AdvisorFixReportJson, AppliedFixRecordJson};
pub use build::{BuildFileSummaryJson, BuildSummaryJson, build_gcode_file_stem};
pub use cl_export::{ClExportBundle, ClExportOperation, ClExportSetup};
pub use generate::{GenerateErrorJson, GenerateOpSummaryJson, GenerateReportJson};
pub use simulation::{
    ProjectSimReportJson, RayProbeResultJson, RaySpanJson, RotaryZoneMetricsJson,
    SetupSimReportJson, SmoothPreviewReportJson, TabCheckJson, TabVerificationJson,
};
pub use verify_gcode::{
    BackplotParseSummaryJson, BackplotResolvedStockJson, BackplotResolvedToolJson,
    BackplotTimelineJson, VerifyGcodeReportJson,
};
