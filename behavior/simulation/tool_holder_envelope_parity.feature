@simulation @tools
Feature: Unified Tool Holder Envelope Parity Across CAM, Stock Simulation, and Visual Previews
  As a CNC Machinist
  I want upper tool holder cones, collet nuts, and stickout lengths to share one exact physical envelope across CAM clearance checks, all CPU and GPU stock simulation engines, 3D viewport cutter meshes, and 2D Tool Library schematics
  So that upper holder collisions are caught consistently in simulation and visual cutter previews never show false clearance

  Scenario Outline: CPU and GPU <sim_mode> stock simulation detect upper holder cone collisions matching CAM clearance
    Given a variable "wall_height" with an arbitrary value between 22.0 and 26.0
    And a tall-walled-pocket 3D model with surrounding wall height $wall_height mm above stickout
    And a setup configured for <sim_mode> stock simulation with a flat-endmill cutter
    And an operation whose upper holder cone encroaches into the tall surrounding wall
    And toolpaths have been generated for the setup
    And simulation engine is configured to <engine>
    And a CPU stock simulation baseline has been recorded for the setup
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then <sim_mode> stock simulation reports a critical holder-collision diagnostic
    And gpu-<sim_mode> stock simulation reports a critical holder-collision diagnostic

    Examples:
      | sim_mode           | engine        |
      | top-down-25d       | top-down-25d  |
      | volumetric-3d      | volumetric-3d |
      | rotary-cylindrical | rotary-4-axis |

  Scenario: Oriented indexed stock simulation detects upper holder collisions beyond 40 mm above stickout
    Given a variable "extra_height" with an arbitrary value between 45.0 and 65.0
    And a 4th-axis indexed setup with an overhead obstruction $extra_height mm above cutter stickout
    And an indexed-3plus1 operation whose upper holder body contacts the overhead obstruction
    And toolpaths have been generated for the setup
    And simulation engine is configured to volumetric-3d
    And a CPU stock simulation baseline has been recorded for the setup
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then volumetric-3d stock simulation reports a critical holder-collision diagnostic
    And gpu-volumetric-3d stock simulation reports a critical holder-collision diagnostic

  @gui
  Scenario: 3D cutter preview and 2D Tool Library schematic match the canonical tool holder and stickout envelope
    Given an open desktop workspace
    And a variable "stickout" with an arbitrary value between 18.0 and 32.0
    When I set the active cutter stickout length to $stickout mm in the Tool Library dialog
    Then the 3D viewport cutter mesh matches the canonical holder and stickout envelope within 0.01 mm
    And the 2D cutter schematic renders the holder silhouette at stickout $stickout mm within 0.01 mm
    And the Tool Library dialog stays within 1 px drift across 10 frames
