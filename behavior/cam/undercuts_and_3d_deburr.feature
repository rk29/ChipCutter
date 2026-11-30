@cam @undercut @deburr
Feature: 3D Edge Deburring and Undercut Machining Safety
  As a CNC Machinist
  I want 3D edge deburring to trim clear of adjacent walls, undercut operations to enter and exit in open air, and invalid undercut cutter configurations to be rejected
  So that edges and undercuts are machined cleanly without gouging nearby faces, crashing through overhanging roofs, or rubbing with incompatible cutters

  Scenario: 3D edge deburring trims clear of adjacent walls without gouging nearby faces
    Given a setup with a stepped 3D part whose lower shelf edge meets an adjacent vertical wall
    And a 3D edge deburring operation configured with a positive wall clearance on that shelf edge
    When I generate toolpaths for the setup
    Then the 3D deburring cutting pass trims back short of the adjacent wall by at least the generated wall clearance without gouging nearby faces

  Scenario: Undercut slot and dovetail strategies enter and exit in open air without plunging through overhanging roofs
    Given a setup with raw stock and open-ended T-slot and dovetail undercut operations using matching relieved-neck cutters
    When I generate toolpaths for the setup
    Then both the T-slot and dovetail undercut toolpaths perform all vertical plunges and retracts in open air outside the overhanging roof

  Scenario: Configuring an undercut or underside deburr operation with an incompatible cutter, mismatched dovetail angle, or insufficient neck clearance is rejected with a clear error
    Given a setup containing an underside 3D deburr operation with a non-lollipop cutter, a dovetail operation with a mismatched cutter angle, and a T-slot operation with insufficient neck clearance
    When I validate the undercut and deburr operations in the project
    Then validation rejects each invalid configuration with a clear error explaining the cutter, angle, or neck clearance violation
