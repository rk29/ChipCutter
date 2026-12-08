@cam @contour @tabs
Feature: Outer Contour Holding Tabs
  As a CNC Machinist
  I want outer contour operations to leave holding tabs on the perimeter
  So that the finished part remains attached to the surrounding stock at final breakthrough

  Scenario: Outer contour profiling preserves triangular holding tabs along the perimeter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And triangular holding tabs shorter than the part height
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the toolpath ramps over every generated tab location on every pass below the generated tab top height
    And uncut bridge material remains at every generated tab location connecting the part to the surrounding stock

  Scenario: Outer contour with both roughing and finishing passes preserves holding tabs across all passes
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And the operation uses roughing-and-finishing-passes
    And triangular holding tabs shorter than the part height
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then uncut bridge material remains at every generated tab location connecting the part to the surrounding stock

  Scenario: Automatically placed holding tab markers align with the actual uncut tab bridges even near the perimeter start point
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And the operation uses automatic-seam-tabs
    When I generate toolpaths for the setup
    Then every displayed holding tab marker aligns with the corresponding lifted tab ramp center in the toolpath
