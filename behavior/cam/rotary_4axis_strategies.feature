@cam @rotary
Feature: 4th-Axis Rotary Machining Strategies, Safety Guards, and Surface Quality
  As a CNC Machinist
  I want 2-linear-plus-rotary, wrapped cylindrical, indexed 3+1, and simultaneous 4th-axis strategies to enforce centerline locks, rotary clearance retracts, chuck keep-out guards, overlap warnings, radial height ceilings, and surface accuracy metrology
  So that 4th-axis rotary parts machine smoothly, safely, and accurately across rotary axes

  Scenario: 2-linear-plus-rotary continuous spiral and axial-parallel passes stay locked to the rotary centerline across rotary axes with zero collisions
    Given a rotary-shaft 3D model
    And a 2-linear-plus-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And the operation uses dual-axis-spiral-and-axial
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation
    Then every 2-linear-plus-rotary move stays locked to the rotary centerline
    And 4th-axis rotary stock simulation removes substantial stock material
    And 4th-axis rotary stock simulation reports zero collisions

  Scenario: Wrapping a 2D pocket onto a cylindrical surface maps arc widths to rotary angles on the centerline and simulates cleanly
    Given a 2-linear-plus-rotary setup with cylindrical stock
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses wrapped-cylindrical-pocket
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation
    Then every 2-linear-plus-rotary move stays locked to the rotary centerline
    And the wrapped pocket spans the expected rotary angle and cut radius while removing stock material
    And 4th-axis rotary stock simulation reports zero collisions

  Scenario: Indexed 3+1 machining across multiple shaft faces retracts to rotary clearance between index angles and simulates without collisions
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses indexed-four-shaft-flats
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation
    Then every indexed operation emits its rotary index angle and retracts to rotary clearance at entry and exit
    And 4th-axis rotary stock simulation removes substantial stock material
    And 4th-axis rotary stock simulation reports zero collisions

  Scenario: Simultaneous 4th-axis machining cuts off-centerline helical flutes smoothly without collisions
    Given a helical-flute-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And the operation uses dual-axis-auto-tilt-and-flowline
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation
    Then the simultaneous 4th-axis passes move smoothly off the rotary centerline across rotary axes
    And the fixed-offset helical flowline honors the configured lateral offset
    And 4th-axis rotary stock simulation removes substantial stock material
    And 4th-axis rotary stock simulation reports zero collisions

  Scenario: Assigning a simultaneous 4th-axis operation to a centerline-locked 2-linear-plus-rotary setup is rejected with a clear error
    Given a helical-flute-shaft 3D model
    And a 2-linear-plus-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an actionable error

  Scenario: Lowering the outer radial top height on a stepped rotary shaft reduces roughing passes while remaining gouge-free
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And the operation uses stepped-radial-top-ceiling
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation
    Then lowering the outer radial top height reduces roughing passes for both rotary modes
    And 4th-axis rotary stock simulation stays within configured gouge tolerance
    And 4th-axis rotary stock simulation reports zero collisions

  Scenario: Generating wrapped or indexed rotary toolpaths that intrude into the rotary chuck keep-out zone fails with a clear safety error
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-chuck-keepout fixture
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses chuck-intruding-wrap-and-index
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an actionable error

  Scenario: Wrapping a 2D contour wider than a full 360-degree circumference emits an overlap warning
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-chuck-keepout fixture
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses over-360-wrapped-contour
    When I generate toolpaths for the setup
    Then toolpath generation emits a diagnostic warning

  Scenario: 4th-axis rotary finishing with cusp-height control stays within configured gouge and surface accuracy tolerances
    Given a helical-flute-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And the operation uses cusp-height-rotary-finishing
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation
    Then 4th-axis rotary stock simulation stays within configured gouge tolerance
    And 4th-axis rotary stock simulation reports zero collisions

  Scenario: 4th-axis rotary stock simulation reports per-operation surface metrology and updates in-tolerance coverage monotonically when tolerance changes
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a flat-endmill cutter
    And the operation uses rotary-turning-metrology
    When I run volumetric 3D stock simulation
    And I evaluate rotary surface metrology across tighter and looser tolerances
    Then rotary stock simulation reports finite per-operation surface metrology
    And in-tolerance surface coverage increases monotonically with looser tolerance
