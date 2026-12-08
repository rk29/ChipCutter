@cam @3d-surfacing
Feature: 3D Surfacing Boundaries, Rest Machining, and Overhang Protection
  As a CNC Machinist
  I want 3-axis roughing and finishing operations to respect configured machining boundaries, rest machining, and overhanging roofs
  So that 3D surfacing toolpaths stay inside the intended region, remove remaining stock efficiently, and avoid unsafe plunges through overhangs

  Scenario: 3-axis roughing and finishing strategies respect configured machining boundaries and rest machining
    Given a bossed-curved-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-adaptive operation with a larger-flat-endmill cutter
    And a selected-region boundary with inset-boss-region
    And a 3d-parallel operation with a smaller-ball-nose cutter
    And a selected-region boundary with inset-boss-region
    And the operation uses rest-machining-from-previous
    When I generate toolpaths for the setup
    Then both the 3-axis roughing and finishing cutting passes stay strictly within the configured machining boundary
    And the rest-machined 3-axis finishing pass focuses on remaining stock around the boss and skips already cleared flat areas

  Scenario: 3-axis finishing overhang protection avoids vertical plunges through overhanging roofs
    Given a overhanging-roof 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-parallel operation with a ball-nose cutter
    And a model-silhouette boundary with tool-center
    When I generate toolpaths for the setup
    Then no 3-axis finishing cutting pass plunges vertically through the overhanging roof or dives steeply off the overhang cliff
