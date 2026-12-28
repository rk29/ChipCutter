@simulation
Feature: Accelerated Stock Simulation Parity, Timeline Checkpoints, and Shank Collision Diagnostics
  As a CNC Machinist
  I want GPU-accelerated volumetric and 4th-axis rotary stock simulation to match standard remaining-stock metrology, timeline scrubbing to restore intermediate checkpoints monotonically, wide-shank rubs to be detected explicitly, and top-down simulation to warn when an undercut requires full 3D volumetric simulation
  So that fast previews, timeline inspection, and collision checks stay trustworthy across every machining strategy

  Scenario: GPU-accelerated volumetric 3D stock simulation matches standard remaining-stock metrology and collision diagnostics
    Given a overhanging-roof 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-adaptive operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    And simulation engine is configured to volumetric-3d
    And a CPU stock simulation baseline has been recorded for the setup
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then GPU-accelerated volumetric 3D stock simulation matches standard remaining-stock metrology and collision diagnostics within tolerance
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

  Scenario: GPU-accelerated 4th-axis rotary stock simulation matches standard remaining-stock metrology and collision diagnostics
    Given a overhanging-roof 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And toolpaths have been generated for the setup
    And simulation engine is configured to rotary-4-axis
    And a CPU stock simulation baseline has been recorded for the setup
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then GPU-accelerated 4th-axis rotary stock simulation matches standard remaining-stock metrology and collision diagnostics within tolerance
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

  Scenario Outline: Scrubbing a multi-operation simulation timeline to <point> restores the expected monotonic stock checkpoint
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a short-stickout-endmill cutter
    And a configured short-stickout-deep-pocket fault
    And toolpaths have been generated for the setup
    When I scrub the simulation timeline to <point>
    Then scrubbing the simulation timeline to <point> restores the expected monotonic stock checkpoint

    Examples:
      | point           |
      | midpoint        |
      | end             |
      | crash-timestamp |

  Scenario: Wide-shank rubbing collisions are detected explicitly in volumetric 3D stock simulation
    Given a overhanging-t-flange 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-undercut operation with a reduced-flute-wider-shank cutter
    And toolpaths have been generated for the setup
    And simulation engine is configured to volumetric-3d
    When I run stock simulation
    Then volumetric stock simulation reports critical shank-collision diagnostic

  Scenario: Top-down stock simulation warns when an undercut part requires full 3D volumetric simulation
    Given a overhanging-t-flange 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-undercut operation with a reduced-flute-wider-shank cutter
    And toolpaths have been generated for the setup
    And simulation engine is configured to top-down-25d
    When I run stock simulation
    Then setup stock simulation warns that the undercut feature requires full 3D volumetric stock simulation
