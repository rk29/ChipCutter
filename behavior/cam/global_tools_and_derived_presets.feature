@cam @tools @materials
Feature: Global Tool Library Availability and Physics-Derived Material Presets
  As a CNC Machinist
  I want ChipCutter to flag workpiece material mismatches honestly, generate safe physics-derived cutting presets when a cutter lacks an authored preset for the active material, persist saved derived presets with canonical material IDs, and keep all built-in and custom cutters accessible across machine profiles
  So that switching workpiece materials or machines never hides cutters or silently reuses unsafe cutting parameters

  Scenario: Switching to a workpiece material without an authored preset reports the mismatch in summary and Advisor
    Given a project with an operation using a cutter without an authored cutting preset for the target workpiece material
    And a manual spindle override is applied to the operation
    When I switch the project workpiece material
    And I inspect the preset match summary and Machinability Advisor
    Then the preset match summary and Machinability Advisor report the material mismatch

  Scenario: Applying matching presets upgrades an uncovered material operation to a physics-derived preset while preserving manual overrides
    Given a project with an operation using a cutter without an authored cutting preset for the target workpiece material
    And a manual spindle override is applied to the operation
    And the project workpiece material has been switched to the uncovered target material
    When I apply matching cutting presets to existing operations
    Then the operation uses a safe physics-derived cutting preset
    And the operation preserves the manual spindle override

  Scenario: Undoing a physics-derived preset upgrade restores the operation's prior cutting preset
    Given a project with an operation using a cutter without an authored cutting preset for the target workpiece material
    And matching cutting presets were applied for the uncovered target workpiece material
    When I invoke undo
    Then the operation cutting preset reverts to its prior preset ID

  Scenario: Saving a physics-derived cutting preset onto a project tool persists across project save and reload
    Given a project with an operation using a cutter without an authored cutting preset for the active workpiece material
    When I save the physics-derived cutting preset onto the project tool
    And I save the project file to disk and reload it
    Then the reloaded project preserves the saved cutting preset canonical material ID with Exact match quality
    And the saved cutting preset has safe cutting parameters within the machine limits

  Scenario: Preferred tools for each active machine are prioritized in the global tool library
    Given a global tool library containing custom shop cutters alongside built-in machine tool sets
    When I inspect available cutters in the global tool library across machine profiles
    Then preferred tools for each active machine are prioritized in the global tool library

  Scenario: Non-preferred built-in and custom global cutters remain assignable across machine switches
    Given a global tool library containing custom shop cutters alongside built-in machine tool sets
    And available cutters have been inspected across machine profiles
    When I assign non-preferred built-in and custom global cutters to operations on the active machine
    And I switch the project to another machine profile and assign the custom global cutter to a new operation
    Then non-preferred built-in cutters remain available across machine switches
    And custom global cutters remain assignable across machine switches
