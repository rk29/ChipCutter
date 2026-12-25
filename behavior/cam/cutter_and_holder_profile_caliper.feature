@cam @tools @measurement
Feature: Cutter, Taper, and Holder Profile Caliper
  As a CNC Machinist
  I want to inspect derived cutting-tool dimensions, holder step tables, and exact cutter radius and zone classification at any axial height above the tool tip
  So that I can verify tapered-flute clearance, neck relief, and holder stickout before generating toolpaths or running deep-pocket simulation

  @ignore
  Scenario: Cutter profile caliper reports tip diameter, taper half-angle, and widened axial diameter along a tapered ball-nose flute
    Given a variable "tip_dia" with an arbitrary value between 1.0 and 3.0
    And a variable "taper_deg" with an arbitrary value between 3.0 and 10.0
    And a variable "probe_dz" with an arbitrary value between 4.0 and 10.0
    And a project tool library containing a tapered ball-nose cutter with tip diameter $tip_dia mm and taper half-angle $taper_deg degrees
    When I inspect the tapered cutter profile at axial height $probe_dz mm
    Then I expect that inspected cutter tip diameter is between $(tip_dia - 0.01) and $(tip_dia + 0.01) mm
    And I expect that inspected cutter taper half-angle is between $(taper_deg - 0.05) and $(taper_deg + 0.05) degrees
    And I expect that inspected cutter diameter at probed height is > $tip_dia mm
    And the inspected cutter axial zone at probed height is taper

  @ignore
  Scenario Outline: Cutter profile caliper classifies axial profile zone <expected_zone> along a relieved-neck cutter and holder assembly
    Given a project tool library containing a relieved-neck cutter with a stepped tool holder
    When I inspect the relieved-neck cutter profile at the <expected_zone> axial height
    Then the inspected cutter axial zone at probed height is <expected_zone>
    And I expect that inspected cutter diameter at probed height is > 0 mm

    Examples:
      | expected_zone |
      | flute         |
      | neck          |
      | shank         |
      | holder        |

  @ignore
  Scenario: Cutter profile caliper reports holder step dimensions starting at the configured cutter stickout
    Given a variable "stickout" with an arbitrary value between 22.0 and 38.0
    And a project tool library containing a flat endmill with stickout $stickout mm and a multi-step collet holder
    When I inspect the cutter and holder assembly profile
    Then I expect that inspected holder step count is >= 2
    And I expect that inspected holder starting height is between $(stickout - 0.01) and $(stickout + 0.01) mm

  @ignore
  Scenario Outline: Inspecting a cutter profile with an invalid <fault> request is rejected with a specific error
    Given a project tool library containing a standard flat endmill
    When I submit an invalid <fault> cutter profile query
    Then the cutter profile query is rejected with a <fault> error

    Examples:
      | fault                   |
      | unknown-tool-id         |
      | negative-axial-height   |
