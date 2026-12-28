@simulation @volumetric @rotary
Feature: Volumetric 3D and 4th-Axis Rotary Stock Simulation
  As a CNC Machinist
  I want volumetric stock simulation to preserve overhanging roofs above undercut cuts and 4th-axis rotary simulation to remove material across rotary moves and detect chuck collisions
  So that undercuts and 4th-axis rotary parts are verified accurately in 3D

  Scenario: Volumetric 3D stock simulation preserves overhanging roofs above undercut cuts
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the operation uses overhanging-roof-tslot-undercut
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then volumetric stock simulation carves the undercut cavity
    And volumetric stock simulation preserves the overhanging roof

  Scenario: 4th-axis rotary stock simulation removes stock material across valid rotary cutting moves with zero chuck collisions
    Given a prismatic-block 3D model
    And a 2-linear-plus-rotary setup with cylindrical stock
    And a rotary-chuck-keepout fixture
    And a rotary-2-linear operation with a ball-nose cutter
    When I configure valid-rotary-cutting-moves for the setup
    And I run stock simulation
    Then the valid rotary simulation removes stock material across the rotary moves with no chuck collision diagnostics

  Scenario: 4th-axis rotary stock simulation reports a critical chuck collision when a rotary move intrudes into the chuck keep-out
    Given a prismatic-block 3D model
    And a 2-linear-plus-rotary setup with cylindrical stock
    And a rotary-chuck-keepout fixture
    And a rotary-2-linear operation with a ball-nose cutter
    When I configure chuck-intruding-rotary-move for the setup
    And I run stock simulation
    Then 4th-axis-rotary stock simulation reports critical chuck-collision diagnostic
