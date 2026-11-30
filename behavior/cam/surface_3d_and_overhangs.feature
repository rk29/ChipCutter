@cam @3d-surfacing
Feature: 3D Surfacing Boundaries, Rest Machining, and Overhang Protection
  As a CNC Machinist
  I want 3-axis roughing and finishing operations to respect configured machining boundaries, rest machining, and overhanging roofs
  So that 3D surfacing toolpaths stay inside the intended region, remove remaining stock efficiently, and avoid unsafe plunges through overhangs

  Scenario: 3-axis roughing and finishing strategies respect configured machining boundaries and rest machining
    Given a setup with a curved 3D part containing a raised boss and a selected machining boundary inside the part
    And a 3-axis roughing operation followed by a smaller ball-nose 3-axis finishing operation with rest machining inside that machining boundary
    When I generate toolpaths for the setup
    Then both the 3-axis roughing and finishing cutting passes stay strictly within the configured machining boundary
    And the rest-machined 3-axis finishing pass focuses on remaining stock around the boss and skips already cleared flat areas

  Scenario: 3-axis finishing overhang protection avoids vertical plunges through overhanging roofs
    Given a setup with a 3D part featuring an overhanging roof above a lower floor
    And a 3-axis finishing operation covering both the overhanging roof and the lower floor
    When I generate toolpaths for the setup
    Then no 3-axis finishing cutting pass plunges vertically through the overhanging roof or dives steeply off the overhang cliff
