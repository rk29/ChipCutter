@cam @contour @tabs @rest
Feature: Outer Contour Rectangular Holding Tabs and 2D Rest Machining
  As a CNC Machinist
  I want rectangular holding tabs to lift vertically across tab bridges and 2D rest machining to finish only uncut corners
  So that parts stay held during cutout and small finishing cutters do not waste time recutting open air

  Scenario: Outer contour profiling with rectangular holding tabs retracts vertically over every tab bridge
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation
    And the operation uses outer-perimeter-profile
    And rectangular holding tabs shorter than the part height
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the toolpath retracts vertically up and bridges horizontally across every generated rectangular tab location
    And uncut bridge material remains at every generated tab location connecting the part to the surrounding stock

  Scenario: 2D rest machining restricts finishing cuts to tight corners left uncut by a larger roughing cutter
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    When I generate toolpaths for the setup
    Then the rest machining toolpath cuts only the tight corner material left uncut by the larger roughing cutter
