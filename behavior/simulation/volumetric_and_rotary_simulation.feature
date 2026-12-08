@simulation @volumetric @rotary
Feature: Volumetric 3D and 4th-Axis Rotary Stock Simulation
  As a CNC Machinist
  I want volumetric stock simulation to preserve overhanging roofs above undercut cuts and 4th-axis rotary simulation to remove material across rotary moves and detect chuck collisions
  So that undercuts and 4th-axis rotary parts are verified accurately in 3D

  Scenario: Volumetric 3D stock simulation preserves overhanging roofs above undercut cuts
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the operation uses overhanging-roof-tslot-undercut
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation
    Then volumetric stock simulation carves the undercut cavity while preserving the overhanging roof

  Scenario: 4th-axis rotary stock simulation removes material across rotary moves and detects rotary chuck collisions
    Given a prismatic-block 3D model
    And a 2-linear-plus-rotary setup with cylindrical stock
    And a rotary-chuck-keepout fixture
    And a rotary-2-linear operation with a ball-nose cutter
    When I configure valid rotary cutting moves for the setup
    And I run 4th-axis rotary stock simulation
    And I configure a rotary move entering the chuck keep-out zone for the setup
    And I run 4th-axis rotary stock simulation
    Then the valid rotary simulation removes stock material across the rotary moves with no chuck collision diagnostics
    And 4th-axis rotary stock simulation reports a critical chuck collision diagnostic
