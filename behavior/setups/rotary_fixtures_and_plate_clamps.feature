@setups @workholding
Feature: 4th-Axis Rotary Module Fixtures, Metric Fixture Plate Defaults, and Balanced Clamps
  As a CNC Machinist
  I want built-in 4th-axis rotary module collision fixtures with selectable jaw chucks and tailstocks, staggered metric modular fixture plates, friendly machine alias resolution, and opposing balanced clamps
  So that 4th-axis and modular fixture-plate setups stay protected against headstock, chuck, tailstock, and clamp collisions

  Scenario: Built-in 4th-axis rotary module fixtures protect headstock, chuck, and tailstock from collisions
    Given a 4th-axis rotary setup with cylindrical stock and a built-in rotary machine profile
    When I add a built-in 4th-axis rotary module fixture with configurable jaw chuck and tailstock and test a toolpath encroaching into the rotary assembly
    Then the rotary module fixture resolves headstock, chuck, and tailstock keep-out geometry with four-jaw and three-jaw options
    And simulation catches fixture collisions against the rotary assembly while safe-clearance operations finish with zero collisions

  Scenario: Metric modular fixture plate defaults to staggered combined holes, resolves friendly machine aliases, and balances clamps on opposite ends
    Given a part mounted on raw stock ready for a metric modular fixture plate flip setup
    When I inspect the default metric modular fixture plate grid, resolve the Makera Z1 machine alias, and run the modular plate flip wizard with two clamps
    Then the metric modular fixture plate defaults to a staggered combined hole grid and the Makera Z1 alias resolves cleanly to the Makera Z1 profile
    And the two generated low-profile clamps are positioned on opposing ends or sides of the workpiece with zero fixture collisions
