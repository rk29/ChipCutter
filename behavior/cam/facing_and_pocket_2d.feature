@cam @facing @pocket
Feature: 2.5D Facing and Pocket Clearing
  As a CNC Machinist
  I want facing operations to honor machining boundaries and 2D pockets to clear enclosed cavities and open bosses safely
  So that flat surfaces and pockets machine accurately without plunging into solid material or violating cutter limits

  Scenario Outline: Facing respects <boundary> boundaries with <containment> containment
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with <containment> <boundary> boundary
    When I generate toolpaths for the setup
    Then the facing toolpath machines the top allowance within the <case> boundary envelope

    Examples:
      | boundary         | containment  | case                         |
      | stock-box        | tool-outside | stock-box-tool-outside       |
      | model-silhouette | tool-center  | model-silhouette-tool-center |
      | selected-region  | tool-inside  | selected-region-tool-inside  |

  Scenario: 2D Pocket clears an enclosed pocket via helical ramp entry inside the pocket walls
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation
    And the operation uses enclosed-helical-pocket
    When I generate toolpaths for the setup
    Then the enclosed pocket enters via a helical ramp inside the pocket walls

  Scenario: 2D Pocket clears outside a raised boss to stock edges via open-air entry
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation
    And the operation uses outside-boss-to-stock
    When I generate toolpaths for the setup
    Then the outside-boss pocket enters from open air outside the stock edge
    And the outside-boss pocket clears around the raised boss without gouging it

  Scenario: Attempting to clear a pocket narrower than the assigned cutter diameter fails with a cutter-exceeds-pocket-width error
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation
    And the operation uses undersized-narrow-pocket
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with a cutter-exceeds-pocket-width CAM error

  Scenario: Inside-out 2D Pocket enters wide enclosed pockets via helical ramp regardless of stepover remainder
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation
    And the operation uses wide-inside-out-pocket
    When I generate toolpaths for the setup
    Then the enclosed pocket enters via a helical ramp inside the pocket walls
