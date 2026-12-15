@simulation
Feature: Accelerated Stock Simulation Parity, Timeline Checkpoints, and Shank Collision Diagnostics
  As a CNC Machinist
  I want GPU-accelerated volumetric and 4th-axis rotary stock simulation to match standard remaining-stock metrology, timeline scrubbing to restore intermediate checkpoints monotonically, wide-shank rubs to be detected explicitly, and top-down simulation to warn when an undercut requires full 3D volumetric simulation
  So that fast previews, timeline inspection, and collision checks stay trustworthy across every machining strategy

  Scenario: GPU-accelerated volumetric and 4th-axis rotary stock simulation matches standard remaining-stock metrology and collision diagnostics within tolerance
    Given a overhanging-roof 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-adaptive operation with a flat-endmill cutter
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    When I generate toolpaths for the setup
    And I run gpu-volumetric-3d stock simulation
    And I run gpu-rotary-4-axis stock simulation
    Then GPU-accelerated volumetric and 4th-axis rotary stock simulation matches standard remaining-stock metrology and collision diagnostics within tolerance
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

  Scenario: Scrubbing a multi-operation simulation timeline to intermediate and crash timestamps restores checkpoints accurately with monotonic material removal
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a short-stickout-endmill cutter
    And a configured short-stickout-deep-pocket fault
    When I generate toolpaths for the setup
    And I run setup stock simulation
    And I scrub the simulation timeline to midpoint
    And I scrub the simulation timeline to end
    And I scrub the simulation timeline to crash-timestamp
    Then scrubbing the simulation timeline restores intermediate and crash checkpoints accurately with monotonically decreasing remaining stock volume

  Scenario: Wide-shank rubbing collisions are detected explicitly and top-down stock simulation warns when an undercut part requires full 3D volumetric simulation
    Given a overhanging-t-flange 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-undercut operation with a reduced-flute-wider-shank cutter
    When I generate toolpaths for the setup
    And I run setup stock simulation
    And I run volumetric-3d stock simulation
    Then volumetric stock simulation reports critical shank-collision diagnostic
    And setup stock simulation warns that the undercut feature requires full 3D volumetric stock simulation
