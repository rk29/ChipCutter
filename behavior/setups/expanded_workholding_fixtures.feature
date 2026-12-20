@setups @workholding
Feature: Expanded Workholding Fixtures
  As a CNC Machinist
  I want to clamp and support stock with V-blocks, low-profile machinist vises, matched machinist parallels, and 1-2-3 setup blocks
  So that round, low-profile, and elevated workpieces are seated accurately, validated against fixture limits, and protected from tool and rapid collisions

  Scenario: V-block workholding seats cylindrical stock tangent to the V-cradle and guards against rapid collisions
    Given a 3-axis setup with cylindrical-bar-x stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses two-zone-across-stock-pockets
    And v-block-with-overhead-clamp mounted on the setup
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the cylindrical stock seats tangent to the V-cradle walls at the expected seating height
    And rapid moves clear all setup fixtures with zero fixture collisions

  Scenario: Low-profile vise preset clamps stock within its jaw capacity with reversible step jaws and guards against rapid collisions
    Given a 3-axis setup with vise-capacity-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses two-zone-across-stock-pockets
    And low-profile-vise-step-jaws mounted on the setup
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the low-profile vise clamps the stock on the reversible step jaws with its base body seated beneath the stock
    And rapid moves clear all setup fixtures with zero fixture collisions

  Scenario: Low-profile vise reports a jaw-capacity error when stock width exceeds maximum jaw opening
    Given a 3-axis setup with oversized-vise-box stock
    When I add low-profile-vise to the setup
    And I validate the project
    Then project validation reports a stock-exceeds-vise-jaw-capacity setup error

  Scenario: Matched machinist parallels elevate stock for a safe central through-cut without fixture collisions
    Given a 3-axis setup with through-cut-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses central-through-cut-pocket
    And matched-machinist-parallels mounted on the setup
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the matched machinist parallels elevate the stock with an open central through-cut channel
    And setup stock simulation reports zero fixture-collisions

  Scenario: A cutter pass encroaching into matched machinist parallels reports a critical fixture collision
    Given a 3-axis setup with through-cut-box stock
    And matched-machinist-parallels mounted on the setup
    When I configure a cutter pass encroaching into the setup fixture
    And I run setup stock simulation
    Then setup stock simulation reports critical fixture-collision diagnostic

  Scenario Outline: 1-2-3 setup blocks support stock at the exact height for each face-up orientation with collision guarding
    Given a 3-axis setup with riser-block-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses two-zone-across-stock-pockets
    And 1-2-3 setup blocks mounted in <orientation> orientation
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the 1-2-3 setup blocks match the <orientation> orientation height
    And rapid moves clear all setup fixtures with zero fixture collisions

    Examples:
      | orientation   |
      | flat-1-up     |
      | on-edge-2-up  |
      | standing-3-up |

  Scenario: Saving and reloading a setup with 1-2-3 setup blocks preserves standard, orientation, and spacing
    Given a 3-axis setup with riser-block-box stock
    And setup-blocks-1-2-3 mounted on the setup
    When I save the project file to disk and reload it
    Then the reloaded project preserves the 1-2-3 setup blocks standard, orientation, and spacing
