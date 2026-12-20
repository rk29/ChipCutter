@setups @nesting
Feature: 2D Sheet Nesting, Grain-Direction Rotation, and Shared Holding Tabs
  As a CNC Machinist
  I want to nest multiple part models and quantities onto a fixed sheet with tool-diameter clearance, border margin, and grain-direction rotation rules, see clear overflow feedback when parts exceed sheet capacity, and bridge adjacent nested parts with shared holding tabs
  So that sheet goods are used efficiently while keeping every cutout securely held during final breakthrough

  Scenario: Nest multiple parts and instances onto a fixed sheet respecting tool-diameter clearance, border margin, and optional stock sizing
    Given a variable "clearance" with an arbitrary value between 4 and 6
    And a variable "margin" with an arbitrary value between 6 and 10 that is not equal to $clearance
    And a multi-model project with multiple part models and requested instance quantities in one 3-axis setup
    When I nest the setup parts onto a fixed sheet with clearance $clearance mm and border margin $margin mm
    Then every placed part fits inside the $margin mm sheet border margin with at least $clearance mm clearance between neighbors
    And the setup stock dimensions match the configured nesting sheet

  Scenario Outline: Enforce grain-direction rotation rules during sheet nesting
    Given a multi-model project with elongated part models in one 3-axis setup
    When I nest the setup parts under <mode> grain-direction rotation mode
    Then the <mode> grain-direction rotation mode restricts each placed part orientation strictly to its allowed rotation angles

    Examples:
      | mode           |
      | locked         |
      | grain-parallel |
      | orthogonal     |
      | angle-step     |

  Scenario: Report unplaced overflow parts clearly without silently discarding parts when requested quantities exceed sheet capacity
    Given a multi-model project with requested part quantities exceeding the available fixed sheet capacity
    When I nest the setup parts onto the fixed sheet
    Then the nesting layout places as many non-overlapping parts as fit within the sheet
    And every unplaced overflow part is reported clearly without silently discarding unplaced parts

  Scenario: Generate outer contour toolpaths with shared holding tabs bridging adjacent nested parts while keeping every bridge intact in stock simulation
    Given a multi-model project with adjacent nested part models in one 3-axis setup
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And shared holding tabs enabled between closely spaced nested parts
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the contour toolpath lifts over every shared holding tab bridge between adjacent nested parts
    And uncut bridge material remains intact at every shared holding tab location in stock simulation

  Scenario Outline: Reject an invalid sheet nesting parameter without altering existing placements
    Given a multi-model project with multiple part models placed independently in one 3-axis setup
    When I attempt to nest the setup parts with <nest_fault>
    Then the sheet nesting request fails with a <nest_fault> error without modifying existing placements

    Examples:
      | nest_fault                |
      | non-positive-sheet-width  |
      | non-positive-sheet-height |
      | negative-tool-clearance   |
      | negative-border-margin    |
