@gui @panels @simulation
Feature: Application Settings, Machine Manager, G-Code Preview, and Simulation UI Controls
  As a CNC Machinist
  I want to configure preferences, customize CNC machine profiles, verify split-by-tool G-code safety gates, control simulation playback, and inspect shaded 3D heatmaps
  So that every machine setting, post-processor check, and visual simulation review behaves predictably before I cut metal

  Scenario: Stepping through every section of Application Settings updates desktop preferences cleanly
    Given an open desktop workspace
    When I step through every section of Application Settings and update desktop preferences
    Then every Application Settings section renders with stable layout and applies the updated preferences

  Scenario: Browsing, cloning, customizing, applying, and deleting a custom machine profile in Machine Manager works cleanly
    Given an open desktop workspace
    When I browse, clone, customize, apply, and delete a custom machine profile in Machine Manager
    Then Machine Manager maintains stable layout and completes custom profile cloning, editing, assignment, and deletion cleanly

  Scenario: Inspecting split-by-tool G-code tabs, switching post profiles, and triggering export safety gates works safely
    Given an open desktop workspace
    When I inspect split-by-tool G-code tabs, switch post profiles, and trigger export safety gates in G-Code Preview
    Then G-Code Preview renders split files, updates post profiles, and enforces stable safety-gate confirmations

  Scenario: Driving playback controls, scrubbing modes, tolerances, and metrology cards in the Simulation panel updates timeline state
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I drive playback transport controls, scrubbing modes, tolerances, and metrology cards in the Simulation panel
    Then the Simulation panel transport, scrubbing, tolerance reset, and metrology cards update cleanly

  Scenario: Switching the simulation stock display to error-deviation renders the deviation heatmap and legend cleanly
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I switch the simulation stock display to error-deviation and capture the 3D viewport
    Then the error-deviation stock view renders its legend and shaded heatmap snapshot cleanly

  Scenario: Switching the simulation stock display to cutting-speed renders the peripheral speed heatmap and legend cleanly
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I switch the simulation stock display to cutting-speed and capture the 3D viewport
    Then the cutting-speed stock view renders its legend and shaded heatmap snapshot cleanly

  Scenario: Switching the simulation stock display to surface-finish renders the surface finish heatmap and legend cleanly
    Given an open desktop workspace
    And the workspace contains generated toolpaths and completed stock simulation results
    When I switch the simulation stock display to surface-finish and capture the 3D viewport
    Then the surface-finish stock view renders its legend and shaded heatmap snapshot cleanly

  Scenario: Capturing extended 3D viewport snapshots renders daylight ghost-part, fixture-plate grid, rotary sector, and active transform handle highlights
    Given an open desktop workspace
    When I capture offscreen 3D viewport snapshots across daylight ghost-part, fixture-plate grid, rotary sector, and active transform handle modes
    Then every extended 3D viewport snapshot renders non-blank shaded visuals distinct from the baseline scene
