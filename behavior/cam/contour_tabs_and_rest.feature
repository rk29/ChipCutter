@cam @contour @tabs @rest
Feature: Outer Contour Rectangular Holding Tabs and 2D Rest Machining
  As a CNC Machinist
  I want rectangular holding tabs to lift vertically across tab bridges and 2D rest machining to finish only uncut corners
  So that parts stay held during cutout and small finishing cutters do not waste time recutting open air

  Scenario: Outer contour profiling with rectangular holding tabs retracts vertically over every tab bridge
    Given a setup with an outer perimeter contour operation configured with rectangular holding tabs shorter than the part height
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the toolpath retracts vertically up and bridges horizontally across every generated rectangular tab location
    And uncut bridge material remains at every generated tab location connecting the part to the surrounding stock

  Scenario: 2D rest machining restricts finishing cuts to tight corners left uncut by a larger roughing cutter
    Given a setup with a pocket roughed by a larger cutter followed by a 2D rest machining finishing operation using a smaller cutter
    When I generate toolpaths for the setup
    Then the rest machining toolpath cuts only the tight corner material left uncut by the larger roughing cutter
