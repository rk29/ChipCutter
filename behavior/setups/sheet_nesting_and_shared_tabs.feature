@setups @nesting
Feature: 2D Sheet Nesting, Grain-Direction Rotation, and Shared Holding Tabs
  As a CNC Machinist
  I want to nest multiple part models and quantities onto a fixed sheet with tool-diameter clearance, border margin, and grain-direction rotation rules, see clear overflow feedback when parts exceed sheet capacity, and bridge adjacent nested parts with shared holding tabs
  So that sheet goods are used efficiently while keeping every cutout securely held during final breakthrough

  @ignore
  Scenario: Nest multiple parts and instances onto a fixed sheet respecting tool-diameter clearance, border margin, and optional stock sizing
    Given a multi-model project with multiple part models and requested instance quantities in one 3-axis setup
    When I nest the setup parts onto a fixed sheet with generated tool-diameter clearance, border margin, and sheet stock sizing
    Then every placed part fits inside the sheet border margin with at least the required tool-diameter clearance between neighbors
    And the setup stock dimensions match the configured nesting sheet

  @ignore
  Scenario: Enforce grain-direction rotation rules during sheet nesting across locked, grain-parallel, orthogonal, and angle-step modes
    Given a multi-model project with elongated part models in one 3-axis setup
    When I nest the setup parts under locked grain-direction rotation mode
    And I nest the setup parts under grain-parallel grain-direction rotation mode
    And I nest the setup parts under orthogonal grain-direction rotation mode
    And I nest the setup parts under angle-step grain-direction rotation mode
    Then every grain-direction rotation mode restricts each placed part orientation strictly to its allowed rotation angles

  @ignore
  Scenario: Report unplaced overflow parts clearly without silently discarding parts when requested quantities exceed sheet capacity
    Given a multi-model project with requested part quantities exceeding the available fixed sheet capacity
    When I nest the setup parts onto the fixed sheet
    Then the nesting layout places as many non-overlapping parts as fit within the sheet
    And every unplaced overflow part is reported clearly without silently discarding unplaced parts

  @ignore
  Scenario: Generate outer contour toolpaths with shared holding tabs bridging adjacent nested parts while keeping every bridge intact in stock simulation
    Given a multi-model project with adjacent nested part models in one 3-axis setup
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And shared holding tabs enabled between closely spaced nested parts
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the contour toolpath lifts over every shared holding tab bridge between adjacent nested parts
    And uncut bridge material remains intact at every shared holding tab location in stock simulation

  @ignore
  Scenario: Reject non-positive sheet dimensions or invalid tool spacing cleanly
    Given a multi-model project with multiple part models placed independently in one 3-axis setup
    When I attempt to nest the setup parts with non-positive sheet dimensions or invalid tool spacing
    Then the invalid sheet nesting request is rejected with a clear error without modifying existing placements
