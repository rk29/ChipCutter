#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Consolidated GUI workspace, tabbed lifecycle, status bar, backplot, segmented mesh inspector,
//! and model-less viewport fixture test suite.

mod backplot_gui;
mod common;
mod empty_project_fixtures_viewport;
mod mesh_25d_inspector;
mod tabbed_workspace;
mod workspace_polish;
