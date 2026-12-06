@setups @workholding
Feature: Expanded Workholding Fixtures
  As a CNC Machinist
  I want to clamp and support stock with V-blocks, low-profile machinist vises, matched machinist parallels, and 1-2-3 setup blocks
  So that round, low-profile, and elevated workpieces are seated accurately, validated against fixture limits, and protected from tool and rapid collisions

  @ignore
  Scenario: V-block workholding seats cylindrical stock on the V-cradle and guards against rapid collisions
    Given a setup with cylindrical raw stock and a machining operation across the stock
    And a V-block fixture configured with a V-cradle and overhead clamp supporting the cylindrical stock
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the cylindrical stock seats accurately inside the V-cradle
    And rapid moves clear the V-block and overhead clamp with zero fixture collisions

  @ignore
  Scenario: Low-profile vise preset clamps stock within its jaw capacity with reversible step jaws and guards against rapid collisions
    Given a setup with raw stock within the low-profile vise jaw capacity and a machining operation
    And a low-profile vise preset configured with reversible step jaws clamping the stock
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the low-profile vise clamps the stock on the reversible step jaws with its base body seated beneath the stock
    And rapid moves clear the vise jaws and body with zero fixture collisions

  @ignore
  Scenario: Low-profile vise reports a validation error when stock width exceeds maximum jaw opening
    Given a setup with raw stock wider than the low-profile vise maximum jaw opening
    And a low-profile vise preset clamping the oversized stock
    When I validate the project
    Then project validation reports a jaw opening capacity error for the low-profile vise

  @ignore
  Scenario: Matched machinist parallels elevate stock for through-cuts while guarding against cutter collisions into the parallels
    Given a setup with raw stock elevated on matched machinist parallels and a through-cut machining operation
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the matched machinist parallels support the stock outer edges with an open central through-cut channel
    And stock simulation completes safe through-cuts cleanly while flagging any cutter encroachment into the parallels as a fixture collision

  @ignore
  Scenario: 1-2-3 setup blocks support stock in any of the three face-up orientations with collision guarding and project persistence
    Given a setup with raw stock supported by 1-2-3 setup blocks configured in a selected face-up orientation
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    And I save the project file to disk and reload it
    Then the 1-2-3 setup blocks match the selected face-up orientation height and guard against fixture collisions
    And reloading the saved project preserves the 1-2-3 setup block configuration identically
