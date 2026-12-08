@cam @facing @pocket
Feature: 2.5D Facing and Pocket Clearing
  As a CNC Machinist
  I want facing operations to honor machining boundaries and 2D pockets to clear enclosed cavities and open bosses safely
  So that flat surfaces and pockets machine accurately without plunging into solid material or violating cutter limits

  Scenario: Facing respects stock box, model silhouette, and selected region boundaries with the chosen tool containment
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with tool-outside stock-box boundary
    And a facing operation with tool-center model-silhouette boundary
    And a facing operation with tool-inside selected-region boundary
    When I generate toolpaths for the setup
    Then each facing toolpath machines the top allowance cleanly within its configured boundary and tool containment

  Scenario: 2D Pocket clears enclosed pockets via helical entry and clears outside raised bosses to stock edges via open-air entry
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation
    And the operation uses enclosed-helical-pocket
    And a 2d-pocket operation
    And the operation uses outside-boss-to-stock
    When I generate toolpaths for the setup
    Then the enclosed pocket enters via a helical ramp inside the pocket walls
    And the outside-boss pocket enters from open air outside the stock edge while clearing around the raised boss without gouging it

  Scenario: Attempting to clear a pocket narrower than the assigned cutter diameter fails with a clear error
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation
    And the operation uses undersized-narrow-pocket
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an actionable error

  Scenario: Inside-out 2D Pocket enters wide enclosed pockets via helical ramp regardless of stepover remainder
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation
    And the operation uses wide-inside-out-pocket
    When I generate toolpaths for the setup
    Then the enclosed pocket enters via a helical ramp inside the pocket walls
