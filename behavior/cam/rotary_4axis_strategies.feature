@cam @rotary
Feature: 4th-Axis Rotary Machining Strategies, Safety Guards, and Surface Quality
  As a CNC Machinist
  I want 2-linear-plus-rotary, wrapped cylindrical, indexed 3+1, and simultaneous 4th-axis strategies to enforce centerline locks, rotary clearance retracts, chuck keep-out guards, overlap warnings, radial height ceilings, and surface accuracy metrology
  So that 4th-axis rotary parts machine smoothly, safely, and accurately across rotary axes

  Scenario: 2-linear-plus-rotary continuous spiral and axial-parallel passes stay locked to the rotary centerline across rotary axes with zero collisions
    Given a 2-linear-plus-rotary setup with a 3D rotary shaft inside cylindrical stock configured for continuous spiral and axial-parallel machining across rotary axes
    When I generate and simulate the 2-linear-plus-rotary toolpaths across rotary axes
    Then every 2-linear-plus-rotary move stays locked to the rotary centerline and stock simulation removes material with zero collisions

  Scenario: Wrapping a 2D pocket onto a cylindrical surface maps arc widths to rotary angles on the centerline and simulates cleanly
    Given a 2-linear-plus-rotary setup with a wrapped 2D rectangular pocket sketch on cylindrical stock
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation for the setup
    Then every wrapped pocket move stays locked to the rotary centerline, spans the expected rotary angle and cut radius, and simulates with zero collisions

  Scenario: Indexed 3+1 machining across multiple shaft faces retracts to rotary clearance between index angles and simulates without collisions
    Given a 4th-axis rotary setup with a 3D rotary shaft and indexed 3+1 pocket operations across all four shaft faces
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation for the setup
    Then every indexed operation emits its rotary index angle, retracts to rotary clearance at entry and exit, and simulates with zero collisions

  Scenario: Simultaneous 4th-axis machining cuts off-centerline helical flutes smoothly without collisions
    Given a simultaneous 4th-axis setup with a helical flute shaft configured for auto-tilt spiral and offset flowline machining across rotary axes
    When I generate and simulate the simultaneous 4th-axis helical flute toolpaths
    Then the simultaneous 4th-axis passes move smoothly off the rotary centerline, honor the lateral offset, and simulate with zero collisions

  Scenario: Assigning a simultaneous 4th-axis operation to a centerline-locked 2-linear-plus-rotary setup is rejected with a clear error
    Given a centerline-locked 2-linear-plus-rotary setup containing a simultaneous 4th-axis operation
    When I attempt to generate toolpaths for the rotary setup
    Then rotary toolpath generation fails with an invalid rotary setup error

  Scenario: Lowering the outer radial top height on a stepped rotary shaft reduces roughing passes while remaining gouge-free
    Given a 4th-axis rotary setup with a stepped shaft configured with full stock-top and lowered outer radial top heights
    When I generate and simulate the rotary roughing operations at both radial top heights
    Then lowering the outer radial top height reduces roughing passes for both rotary modes while remaining collision-free and gouge-free

  Scenario: Generating wrapped or indexed rotary toolpaths that intrude into the rotary chuck keep-out zone fails with a clear safety error
    Given a 4th-axis rotary setup with wrapped and indexed operations intruding into the rotary chuck keep-out zone
    When I attempt to generate the chuck-intruding wrapped and indexed rotary toolpaths
    Then every chuck-intruding rotary operation is rejected with a rotary chuck keep-out error

  Scenario: Wrapping a 2D contour wider than a full 360-degree circumference emits an overlap warning
    Given a 4th-axis rotary setup with a wrapped 2D operation whose contour width exceeds a full circumference
    When I generate toolpaths for the setup
    Then the generated wrapped toolpath succeeds and emits a full-circumference overlap warning

  Scenario: 4th-axis rotary finishing with cusp-height control stays within configured gouge and surface accuracy tolerances
    Given 4th-axis rotary setups configured for simultaneous and 2-linear-plus-rotary cusp-height finishing
    When I generate and simulate the cusp-height rotary finishing toolpaths
    Then both rotary finishing simulations achieve zero collisions and stay within gouge and surface accuracy tolerances

  Scenario: 4th-axis rotary stock simulation reports per-operation surface metrology and updates in-tolerance coverage monotonically when tolerance changes
    Given a 4th-axis rotary setup with a 3D shaft target and a rotary turning operation
    When I run volumetric rotary stock simulation and evaluate metrology across tighter and looser tolerances
    Then rotary stock simulation reports finite per-operation surface metrology and in-tolerance coverage increases monotonically with looser tolerance
