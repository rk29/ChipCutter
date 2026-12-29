@setups @workholding
Feature: 4th-Axis Rotary Module Fixtures, Metric Fixture Plate Defaults, and Balanced Clamps
  As a CNC Machinist
  I want built-in 4th-axis rotary module collision fixtures with selectable jaw chucks and tailstocks, staggered metric modular fixture plates, friendly machine alias resolution, and opposing balanced clamps
  So that 4th-axis and modular fixture-plate setups stay protected against headstock, chuck, tailstock, and clamp collisions

  Scenario: Built-in 4th-axis rotary module fixture defaults to a four-jaw chuck and clears safe rotary passes without collisions
    Given a target machine of class 4-axis-rotary
    And rotary-module-with-chuck-and-tailstock mounted on the setup
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the rotary module fixture defaults to a four-jaw chuck
    And the rotary module fixture resolves headstock, chuck, and tailstock keep-out geometry
    And setup stock simulation reports zero fixture-collisions

  Scenario: A rotary cutter pass encroaching into the 4th-axis rotary module fixture reports a critical fixture collision
    Given a target machine of class 4-axis-rotary with an encroaching rotary pass
    And rotary-module-with-chuck-and-tailstock mounted on the setup
    When I generate toolpaths for the setup
    And I run stock simulation
    Then setup stock simulation reports critical fixture-collision diagnostic

  Scenario: Default metric modular fixture plate uses a staggered combined hole grid
    Given a 3-axis setup with fixture-plate-flip-box stock
    When I add default-metric-fixture-plate to the setup
    Then the metric modular fixture plate defaults to a staggered combined hole grid

  Scenario: Resolving the Makera Z1 machine alias returns canonical ID carvera-z1 and display name Makera Z1
    Given a 3-axis setup with fixture-plate-flip-box stock
    When I resolve the Makera Z1 machine alias
    Then the Makera Z1 machine alias resolves to canonical ID carvera-z1 and display name Makera Z1

  Scenario: Modular fixture plate flip wizard places balanced opposing clamps and simulates collision-free
    Given a 3-axis setup with fixture-plate-flip-box stock
    And the modular-fixture-plate-flip wizard has been executed
    And stock simulation targets all setups
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the two generated low-profile clamps are positioned on opposing ends or sides of the workpiece
    And setup stock simulation reports zero fixture-collisions
    And setup stock simulation reports zero critical-crashes-or-gouges
