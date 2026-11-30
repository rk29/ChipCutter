@cam @facing @pocket
Feature: 2.5D Facing and Pocket Clearing
  As a CNC Machinist
  I want facing operations to honor machining boundaries and 2D pockets to clear enclosed cavities and open bosses safely
  So that flat surfaces and pockets machine accurately without plunging into solid material or violating cutter limits

  Scenario: Facing respects stock box, model silhouette, and selected region boundaries with the chosen tool containment
    Given a setup on a part with stock allowance configured with facing operations for stock box, model silhouette, and selected region boundaries
    When I generate toolpaths for the setup
    Then each facing toolpath machines the top allowance cleanly within its configured boundary and tool containment

  Scenario: 2D Pocket clears enclosed pockets via helical entry and clears outside raised bosses to stock edges via open-air entry
    Given a setup with an enclosed pocket operation and an outside-boss clearing operation to the stock boundary
    When I generate toolpaths for the setup
    Then the enclosed pocket enters via a helical ramp inside the pocket walls
    And the outside-boss pocket enters from open air outside the stock edge while clearing around the raised boss without gouging it

  Scenario: Attempting to clear a pocket narrower than the assigned cutter diameter fails with a clear error
    Given a setup with a 2D Pocket operation whose pocket is narrower than the assigned cutter diameter
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with a clear error stating the pocket is too narrow for the cutter

  @ignore
  Scenario: Inside-out 2D Pocket enters wide enclosed pockets via helical ramp regardless of stepover remainder
    Given a setup with a wide enclosed inside-out 2D Pocket operation whose interior is much larger than the minimum helix diameter
    When I generate toolpaths for the setup
    Then the enclosed pocket enters via a helical ramp inside the pocket walls
