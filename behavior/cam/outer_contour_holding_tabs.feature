@cam @contour @tabs
Feature: Outer Contour Holding Tabs
  As a CNC Machinist
  I want outer contour operations to leave holding tabs on the perimeter
  So that the finished part remains attached to the surrounding stock at final breakthrough

  Scenario: Outer contour profiling preserves triangular holding tabs along the perimeter
    Given a setup with an outer perimeter contour operation configured with triangular holding tabs shorter than the part height
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the toolpath ramps over every generated tab location on every pass below the generated tab top height
    And uncut bridge material remains at every generated tab location connecting the part to the surrounding stock

  @ignore
  Scenario: Outer contour with both roughing and finishing passes preserves holding tabs across all passes
    Given a setup with an outer perimeter contour operation configured with roughing passes, a finishing pass, and triangular holding tabs shorter than the part height
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then uncut bridge material remains at every generated tab location connecting the part to the surrounding stock

  @ignore
  Scenario: Automatically placed holding tab markers align with the actual uncut tab bridges even near the perimeter start point
    Given a setup with an outer perimeter contour operation configured with automatic triangular holding tabs including a tab near the perimeter start point
    When I generate toolpaths for the setup
    Then every displayed holding tab marker aligns with the corresponding lifted tab ramp center in the toolpath
