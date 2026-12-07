@simulation @volumetric @rotary
Feature: Volumetric 3D and 4th-Axis Rotary Stock Simulation
  As a CNC Machinist
  I want volumetric stock simulation to preserve overhanging roofs above undercut cuts and 4th-axis rotary simulation to remove material across rotary moves and detect chuck collisions
  So that undercuts and 4th-axis rotary parts are verified accurately in 3D

  Scenario: Volumetric 3D stock simulation preserves overhanging roofs above undercut cuts
    Given a setup with raw stock and a T-slot undercut operation machined beneath an overhanging roof
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation for the setup
    Then volumetric stock simulation carves the undercut cavity while preserving the overhanging roof

  Scenario: 4th-axis rotary stock simulation removes material across rotary moves and detects rotary chuck collisions
    Given a 4th-axis rotary setup with a 3D part inside cylindrical stock and a rotary chuck keep-out zone
    When I configure valid rotary cutting moves for the setup
    And I run 4th-axis rotary stock simulation for the setup
    And I configure a rotary move entering the chuck keep-out zone
    And I run 4th-axis rotary stock simulation for the setup
    Then the valid rotary simulation removes stock material across the rotary moves with no chuck collision diagnostics
    And the rotary move entering the chuck keep-out zone reports a critical collision diagnostic
