@setups @multimodel
Feature: Multi-Model Arrangement, Alignment, and Consistent Part Orientation
  As a CNC Machinist
  I want to arrange multiple part models in linear rows or two-dimensional grids, align selected parts to shared reference planes, orient parts consistently across setups, and receive clear errors for invalid spacing or unknown parts
  So that multi-part layouts stay grounded, predictable, and consistent whether configured interactively or through automation

  Scenario: Arrange multiple imported part models in a linear X row with explicit spacing and stock-bottom grounding
    Given a variable "gap" with an arbitrary value between 4 and 12
    And a multi-model project with multiple part models placed independently in one 3-axis setup
    When I arrange the setup parts in a linear row with gap $gap mm and stock-bottom grounding
    Then every linearly arranged part model is spaced by $gap mm along X and grounded to the stock bottom

  Scenario: Arrange multiple imported part models in a wrapped two-dimensional grid with explicit spacing and stock-bottom grounding
    Given a variable "gap" with an arbitrary value between 4 and 12
    And a multi-model project with multiple part models placed independently in one 3-axis setup
    When I arrange the setup parts in a wrapped 2D grid with gap $gap mm and stock-bottom grounding
    Then every grid-arranged part model is non-overlapping with $gap mm row and column spacing grounded to stock bottom

  Scenario: Arrange multiple imported part models in a linear Y column with explicit spacing and stock-bottom grounding
    Given a variable "gap" with an arbitrary value between 4 and 12
    And a multi-model project with multiple part models placed independently in one 3-axis setup
    When I arrange the setup parts in a linear Y column with gap $gap mm and stock-bottom grounding
    Then every arranged part model is stacked along Y with gap $gap mm, centered in X, and grounded to the stock bottom

  Scenario Outline: Align a subset of setup parts to a shared reference plane while leaving non-selected parts undisturbed
    Given a multi-model project with multiple part models at distinct positions in one 3-axis setup
    When I align a subset of setup parts to the shared <align_plane> reference plane
    Then the aligned parts share the target <align_plane> reference plane
    And non-selected setup parts remain undisturbed

    Examples:
      | align_plane |
      | bottom      |
      | top         |
      | center      |

  Scenario Outline: Apply a single pose operation to a setup part consistently across project poses without altering unrelated setups
    Given a multi-model project with an imported 3D model placed in a 3-axis setup
    When I apply <pose_op> to the setup part
    Then the setup part reflects <pose_op> without altering unrelated setups

    Examples:
      | pose_op    |
      | axis-angle |
      | flat-face  |
      | z-level    |

  Scenario Outline: Reject an invalid arrangement request without modifying existing placements
    Given a multi-model project with multiple part models placed independently in one 3-axis setup
    When I attempt to arrange setup parts with <arrange_fault>
    Then the arrangement request fails with a <arrange_fault> error without modifying existing placements

    Examples:
      | arrange_fault    |
      | negative-spacing |
      | unknown-part-id  |
