@setups @workholding
Feature: Expanded Workholding Fixtures
  As a CNC Machinist
  I want to clamp and support stock with V-blocks, low-profile machinist vises, matched machinist parallels, and 1-2-3 setup blocks
  So that round, low-profile, and elevated workpieces are seated accurately, validated against fixture limits, and protected from tool and rapid collisions

  @ignore
  Scenario: V-block workholding seats cylindrical stock on the V-cradle and guards against rapid collisions
    Given a setup with cylindrical raw stock and a machining operation across the stock
    When I add a V-block fixture with an overhead clamp to the setup
    And I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the cylindrical stock seats accurately inside the V-cradle
    And rapid moves clear all setup fixtures with zero fixture collisions

  @ignore
  Scenario: Low-profile vise preset clamps stock within its jaw capacity with reversible step jaws and guards against rapid collisions
    Given a setup with raw stock within the low-profile vise jaw capacity and a machining operation
    When I add a low-profile vise preset with reversible step jaws to the setup
    And I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the low-profile vise clamps the stock on the reversible step jaws with its base body seated beneath the stock
    And rapid moves clear all setup fixtures with zero fixture collisions

  @ignore
  Scenario: Low-profile vise reports a validation error when stock width exceeds maximum jaw opening
    Given a setup with raw stock wider than the low-profile vise maximum jaw opening
    When I add a low-profile vise preset to the setup
    And I validate the project
    Then project validation reports a jaw opening capacity error for the low-profile vise

  @ignore
  Scenario: Matched machinist parallels elevate stock for through-cuts while guarding against cutter collisions into the parallels
    Given a setup with raw stock and a central through-cut machining operation
    When I add matched machinist parallels supporting the stock outer edges to the setup
    And I generate toolpaths for the setup
    And I run stock simulation for the setup
    And I simulate a cutter pass encroaching into the matched machinist parallels
    Then the matched machinist parallels elevate the stock with an open central through-cut channel
    And the safe through-cut simulation reports zero fixture collisions
    And the encroaching cutter pass reports a critical fixture collision diagnostic

  @ignore
  Scenario: 1-2-3 setup blocks support stock in any of the three face-up orientations with collision guarding and project persistence
    Given a setup with raw stock and a machining operation across the stock
    When I add 1-2-3 setup blocks in a selected face-up orientation to the setup
    And I generate toolpaths for the setup
    And I run stock simulation for the setup
    And I save the project file to disk and reload it
    Then the 1-2-3 setup blocks match the selected face-up orientation height
    And rapid moves clear all setup fixtures with zero fixture collisions
    And reloading the saved project preserves the 1-2-3 setup block configuration identically
