@setups @workholding
Feature: Expanded Workholding Fixtures
  As a CNC Machinist
  I want to clamp and support stock with V-blocks, low-profile machinist vises, matched machinist parallels, and 1-2-3 setup blocks
  So that round, low-profile, and elevated workpieces are seated accurately, validated against fixture limits, and protected from tool and rapid collisions

  Scenario: V-block workholding seats cylindrical stock on the V-cradle and guards against rapid collisions
    Given a 3-axis setup with cylindrical-bar-x stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses two-zone-across-stock-pockets
    When I add v-block-with-overhead-clamp to the setup
    And I generate toolpaths for the setup
    And I run setup stock simulation
    Then the cylindrical stock seats accurately inside the V-cradle
    And rapid moves clear all setup fixtures with zero fixture collisions

  Scenario: Low-profile vise preset clamps stock within its jaw capacity with reversible step jaws and guards against rapid collisions
    Given a 3-axis setup with vise-capacity-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses two-zone-across-stock-pockets
    When I add low-profile-vise-step-jaws to the setup
    And I generate toolpaths for the setup
    And I run setup stock simulation
    Then the low-profile vise clamps the stock on the reversible step jaws with its base body seated beneath the stock
    And rapid moves clear all setup fixtures with zero fixture collisions

  Scenario: Low-profile vise reports a validation error when stock width exceeds maximum jaw opening
    Given a 3-axis setup with oversized-vise-box stock
    When I add low-profile-vise to the setup
    And I validate the project
    Then project validation reports validation-error

  Scenario: Matched machinist parallels elevate stock for through-cuts while guarding against cutter collisions into the parallels
    Given a 3-axis setup with through-cut-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses central-through-cut-pocket
    When I add matched-machinist-parallels to the setup
    And I generate toolpaths for the setup
    And I run setup stock simulation
    And I configure a cutter pass encroaching into the setup fixture
    And I run setup stock simulation
    Then the matched machinist parallels elevate the stock with an open central through-cut channel
    And setup stock simulation reports zero fixture-collisions
    And setup stock simulation reports critical fixture-collision diagnostic

  Scenario: 1-2-3 setup blocks support stock in any of the three face-up orientations with collision guarding and project persistence
    Given a 3-axis setup with riser-block-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses two-zone-across-stock-pockets
    When I add setup-blocks-1-2-3 to the setup
    And I generate toolpaths for the setup
    And I run setup stock simulation
    And I save the project file to disk and reload it
    Then the 1-2-3 setup blocks match the selected face-up orientation height
    And rapid moves clear all setup fixtures with zero fixture collisions
    And reloading the saved project preserves the configured state identically
