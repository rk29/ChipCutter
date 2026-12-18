@setups @multimodel
Feature: Multi-Model Arrangement, Alignment, and Consistent Part Orientation
  As a CNC Machinist
  I want to arrange multiple part models in linear rows or two-dimensional grids, align selected parts to shared reference planes, orient parts consistently across setups, and receive clear errors for invalid spacing or unknown parts
  So that multi-part layouts stay grounded, predictable, and consistent whether configured interactively or through automation

  Scenario: Arrange multiple imported part models in a linear row and in a wrapped two-dimensional grid with explicit spacing and stock-bottom grounding
    Given a multi-model project with multiple part models placed independently in one 3-axis setup
    When I arrange the setup parts in a linear row with generated spacing and stock-bottom grounding
    And I arrange the setup parts in a wrapped two-dimensional grid with generated spacing and stock-bottom grounding
    Then every arranged part model is non-overlapping with the configured spacing and grounded to the stock bottom

  Scenario: Arrange multiple imported part models in a linear Y column with explicit spacing and stock-bottom grounding
    Given a multi-model project with multiple part models placed independently in one 3-axis setup
    When I arrange the setup parts in a linear Y column with generated spacing and stock-bottom grounding
    Then every arranged part model is stacked along Y with the configured spacing, centered in X, and grounded to the stock bottom

  Scenario: Align multiple setup parts to shared bottom, top, and center planes while leaving non-selected parts undisturbed
    Given a multi-model project with multiple part models at distinct positions in one 3-axis setup
    When I align a subset of setup parts to shared bottom, top, and center reference planes
    Then the aligned parts share the target bottom, top, and center planes while non-selected parts remain undisturbed

  Scenario: Apply axis-angle rotation, flat-face orientation, and Z-leveling to a setup part consistently across project poses
    Given a multi-model project with an imported 3D model placed in a 3-axis setup
    When I apply axis-angle rotation, flat-face orientation, and Z-leveling to the setup part
    Then the setup part pose updates consistently across the project without altering unrelated setups

  Scenario: Reject invalid arrangement spacing or unknown part identifiers with clear error messages
    Given a multi-model project with multiple part models placed independently in one 3-axis setup
    When I attempt to arrange setup parts with invalid spacing or an unknown part identifier
    Then the invalid arrangement or unknown part request is rejected with a clear error without modifying existing placements
