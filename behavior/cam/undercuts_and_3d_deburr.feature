@cam @undercut @deburr
Feature: 3D Edge Deburring and Undercut Machining Safety
  As a CNC Machinist
  I want 3D edge deburring to trim clear of adjacent walls, undercut operations to enter and exit in open air, and invalid undercut cutter configurations to be rejected
  So that edges and undercuts are machined cleanly without gouging nearby faces, crashing through overhanging roofs, or rubbing with incompatible cutters

  Scenario: 3D edge deburring trims clear of adjacent walls without gouging nearby faces
    Given a stepped-shelf-wall 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And the operation uses shelf-wall-clearance
    When I generate toolpaths for the setup
    Then the 3D deburring cutting pass trims back short of the adjacent wall by at least the generated wall clearance without gouging nearby faces

  Scenario: Undercut slot and dovetail strategies enter and exit in open air without plunging through overhanging roofs
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the operation uses open-ended-undercut
    And a dovetail operation with a dovetail-cutter cutter
    And the operation uses open-ended-undercut
    When I generate toolpaths for the setup
    Then both the T-slot and dovetail undercut toolpaths perform all vertical plunges and retracts in open air outside the overhanging roof

  Scenario: Configuring an undercut or underside deburr operation with an incompatible cutter, mismatched dovetail angle, or insufficient neck clearance is rejected with a clear error
    Given a prismatic-block 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And the operation uses underside-back-chamfer
    And a dovetail operation with a mismatched-angle-dovetail-cutter cutter
    And a slot-undercut operation with a wide-neck-slot-mill cutter
    When I validate the project
    Then project validation reports a validation error
