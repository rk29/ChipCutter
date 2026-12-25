@setups @workholding @measurement
Feature: Setup Resolved Readout and Layout Clearance Measurement
  As a CNC Machinist
  I want to inspect resolved setup stock and clearance planes and measure exact gaps between nested parts, patterned instances, stock, vise jaws, parallels, and flip-jig dowel pins
  So that I can confirm safe workholding seating and cutter-width spacing before generating toolpaths

  @ignore
  Scenario: Setup inspection reports resolved stock dimensions and Z clearance hierarchy in work coordinates
    Given a variable "margin_x" with an arbitrary value between 2.0 and 6.0
    And a variable "margin_y" with an arbitrary value between 2.0 and 6.0 that is not equal to $margin_x
    And a prismatic-block 3D model
    And a 3-axis setup with relative box stock margins $margin_x mm in X and $margin_y mm in Y
    When I inspect the resolved active setup
    Then I expect that setup stock size X exceeds model size X by $(margin_x * 2) mm within 0.05 mm
    And I expect that setup stock size Y exceeds model size Y by $(margin_y * 2) mm within 0.05 mm
    And I expect that setup clearance height is > setup retract height

  @ignore
  Scenario: Setup layout clearance measurement reports part-to-part gaps and sheet border margins for nested parts
    Given a variable "part_gap" with an arbitrary value between 4.0 and 10.0
    And a variable "border_margin" with an arbitrary value between 5.0 and 12.0 that is not equal to $part_gap
    And a prismatic-block 3D model
    And a 3-axis setup with nested sheet layout using $part_gap mm part spacing and $border_margin mm border margin
    When I measure setup layout clearances for the active setup
    Then I expect that layout minimum part-to-part gap is >= $(part_gap - 0.05) mm
    And I expect that layout minimum stock border margin is >= $(border_margin - 0.05) mm

  @ignore
  Scenario: Setup layout clearance measurement reports polar pattern instance count and angular spacing
    Given a variable "instance_count" with an arbitrary integer between 3 and 6
    And a variable "pattern_radius" with an arbitrary value between 25.0 and 45.0
    And a prismatic-block 3D model
    And a 3-axis setup with a polar part pattern of $instance_count instances at radius $pattern_radius mm
    When I measure setup layout clearances for the active setup
    Then I expect that layout placed instance count is $instance_count
    And I expect that layout polar angular spacing is between $(360 / instance_count - 0.5) and $(360 / instance_count + 0.5) degrees

  @ignore
  Scenario: Setup layout clearance measurement reports vise jaw engagement height, parallels channel width, and fixture spacing
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock held in a vise on machinist parallels
    When I measure setup layout clearances for the active setup
    Then I expect that layout vise jaw engagement height is > 0 mm
    And I expect that layout parallels open channel width is > 0 mm
    And I expect that layout minimum fixture-to-fixture gap is > 0 mm

  @ignore
  Scenario: Setup layout clearance measurement verifies flip-jig dowel pin symmetry and dowel-to-part clearance
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock and a two-sided flip jig with dowel pins
    When I measure setup layout clearances for the active setup
    Then I expect that layout flip-jig dowel symmetry error is <= 0.05 mm
    And I expect that layout minimum dowel-to-part clearance is > 0 mm

  @ignore
  Scenario: Measuring setup layout clearances for an out-of-range setup index is rejected with a setup-out-of-range error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an out-of-range setup index layout clearance query
    Then the layout clearance query is rejected with an out-of-range-setup-index error
