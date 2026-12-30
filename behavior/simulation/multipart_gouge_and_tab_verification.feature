@simulation @verification
Feature: Multi-Part Gouge Attribution, Rotary Centerline Advisories, Fixture Collisions, Carryover, and Holding-Tab Checks
  As a CNC Machinist
  I want stock simulation to identify the exact gouged body on multi-part and rotary setups, warn on eccentric polar rotary voids, distinguish rapid and shank fixture collisions, carry two-sided volumetric stock into 2.5D heightmap setups, and verify both severed and shared-bridge holding tabs
  So that complex multi-body, rotary, fixtured, and nested jobs catch every defect before reaching the spindle

  Scenario: Multi-part simulation gouge attribution names the exact gouged body
    Given a multi-body dual-bracket 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing pass gouging the second bracket body
    When I run stock simulation
    Then stock simulation attributes the target-part gouge to the second bracket body

  Scenario: Rotary 4th-axis gouge attribution at a non-zero A index angle names the gouged part body
    Given a rotary-indexed-gouge 4-axis project indexed at 90 degrees
    When I run stock simulation
    Then stock simulation attributes the rotary target-part gouge to the indexed part body

  Scenario: Polar rotary simulation reports an off-axis centerline-void advisory for an eccentric rotary part
    Given an eccentric off-axis rotary 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    And simulation engine is configured to rotary-4-axis
    When I run stock simulation
    Then stock simulation reports a polar rotary centerline-void warning diagnostic

  Scenario: Rapid traverse into a workholding clamp reports a rapid fixture collision
    Given a 3-axis setup with rectangular-box stock
    And a rapid-path workholding clamp fixture
    When I run stock simulation for the clamp-collision pass
    Then stock simulation reports a rapid-fixture-collision diagnostic

  Scenario: Non-cutting shank contact against a tall clamp reports a shank fixture collision
    Given a 3-axis setup with rectangular-box stock
    And a shank-height workholding clamp fixture
    When I run stock simulation for the clamp-collision pass
    Then stock simulation reports a shank-fixture-collision diagnostic

  Scenario: Two-sided volumetric carryover feeds remaining stock into a downstream 2.5D heightmap setup
    Given a two-sided flipped plate project with volumetric setup 1 and heightmap setup 2 carryover
    When I run multi-setup stock simulation with heightmap carryover
    Then the carried-over heightmap setup reports positive material removal from the preceding volumetric setup

  Scenario: Severed holding-tab verification reports failed tab bridges when an overlapping pass cuts through tabs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation with holding tabs severed by an overlapping clearing pass
    And baseline toolpaths have been generated for the setup
    And setup stock simulation has completed
    When I measure holding-tab bridges on the simulated stock
    Then holding-tab verification reports at least 1 failed severed tab bridge

  Scenario: Shared-bridge holding-tab verification confirms intact bridges between adjacent nested parts
    Given a nested dual-part layout with shared-bridge holding tabs
    And baseline toolpaths have been generated for the setup
    And setup stock simulation has completed
    When I measure holding-tab bridges on the simulated stock
    Then holding-tab verification confirms every shared-bridge holding tab is intact

  Scenario: Vertical plunge with a non-center-cutting endmill reports an unsafe vertical plunge warning
    Given a 3-axis setup with rectangular-box stock
    And a non-center-cutting vertical-plunge fault operation
    When I run stock simulation
    Then stock simulation reports a non-center-cutting vertical-plunge warning

  Scenario: Target-body subset filtering on a three-body assembly attributes gouges strictly to targeted bodies
    Given a three-body target-subset assembly with a pass gouging the second targeted body
    When I run stock simulation
    Then stock simulation attributes the target-part gouge to the second bracket body

  Scenario: Cutting deeper than flute length with an oversized shank reports a critical wide-shank collision
    Given a wide-shank deep-cut collision setup
    When I run stock simulation
    Then stock simulation reports a critical wide-shank collision diagnostic

  Scenario: Vertical plunge with a relieved-neck non-center-cutting slot mill reports an unsafe plunge warning
    Given a relieved-neck slot-mill vertical-plunge fault setup
    When I run stock simulation
    Then stock simulation reports a non-center-cutting vertical-plunge warning
