@setups @workholding
Feature: 4th-Axis Rotary Module Fixtures, Metric Fixture Plate Defaults, and Balanced Clamps
  As a CNC Machinist
  I want built-in 4th-axis rotary module collision fixtures with selectable jaw chucks and tailstocks, staggered metric modular fixture plates, friendly machine alias resolution, and opposing balanced clamps
  So that 4th-axis and modular fixture-plate setups stay protected against headstock, chuck, tailstock, and clamp collisions

  Scenario: Built-in 4th-axis rotary module fixtures protect headstock, chuck, and tailstock from collisions
    Given a 4th-axis rotary setup with cylindrical stock and a built-in rotary machine profile
    When I add a built-in 4th-axis rotary module fixture with configurable jaw chuck and tailstock to the setup
    And I generate toolpaths for the setup
    And I run stock simulation for the setup
    And I configure a cutter pass encroaching into the setup fixture
    And I run 4th-axis rotary stock simulation for the setup
    Then the rotary module fixture defaults to a four-jaw chuck and resolves headstock, chuck, and tailstock keep-out geometry
    And stock simulation reports zero fixture collisions
    And stock simulation reports a critical fixture collision diagnostic

  Scenario: Metric modular fixture plate defaults to staggered combined holes, resolves friendly machine aliases, and balances clamps on opposite ends
    Given a part mounted on raw stock ready for a metric modular fixture plate flip setup
    When I add a default metric modular fixture plate to the setup
    And I resolve the Makera Z1 machine alias
    And I run the modular fixture plate flip wizard with two clamps
    And I generate toolpaths for the setup
    And I run stock simulation across all setups
    Then the metric modular fixture plate defaults to a staggered combined hole grid
    And the Makera Z1 machine alias resolves cleanly to the Makera Z1 profile
    And the two generated low-profile clamps are positioned on opposing ends or sides of the workpiece
    And stock simulation reports zero fixture collisions
    And stock simulation reports zero critical crashes or gouges
