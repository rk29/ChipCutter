@cam @materials @tools
Feature: Global Tool Library and Physics-Derived Material Presets
  As a CNC Machinist
  I want material mismatches to be flagged honestly with automatic physics-derived cutting presets, concrete preset saving, and global tool availability across machines
  So that I can machine any workpiece material with any cutter in my shop safely without losing manual overrides or duplicating tools per machine

  Scenario: Switching to a workpiece material without an authored preset flags the mismatch and upgrades to a physics-derived preset while preserving manual overrides
    Given a project with an operation assigned a cutter whose authored cutting presets do not cover the target workpiece material
    When I apply a manual spindle override to the operation
    And I switch the project to the uncovered workpiece material
    And I inspect the preset match summary and Machinability Advisor
    And I apply matching cutting presets to existing operations
    And I invoke Undo to restore the prior cutting preset
    Then the preset match summary and Machinability Advisor report the material mismatch
    And applying matching presets upgrades the operation to a safe physics-derived cutting preset while preserving the manual spindle override
    And Undo restores the prior cutting preset

  Scenario: Saving a physics-derived cutting preset onto a project tool persists cleanly across project save and reload
    Given a project with an operation using a cutter that has no authored cutting preset for the active workpiece material
    When I save the physics-derived cutting preset onto the project tool
    And I save the project file to disk and reload it
    Then the reloaded project preserves the saved concrete cutting preset as an exact match for the active workpiece material
    And the saved cutting preset has safe cutting parameters within the machine limits

  Scenario: Cutters from the global tool library remain available across machine switches while prioritizing the active machine's preferred tools
    Given a global tool library containing custom shop cutters alongside built-in machine tool sets
    When I inspect available cutters in the global tool library across machine profiles
    And I assign non-preferred built-in and custom global cutters to operations on the active machine
    And I switch the project to another machine profile and assign the custom global cutter to a new operation
    Then preferred tools for each active machine are prioritized in the global tool library
    And non-preferred built-in and custom global cutters remain available and assignable across machine switches
