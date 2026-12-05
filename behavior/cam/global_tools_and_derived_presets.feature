@cam @materials @tools
Feature: Global Tool Library and Physics-Derived Material Presets
  As a CNC Machinist
  I want material mismatches to be flagged honestly with automatic physics-derived cutting presets, concrete preset saving, and global tool availability across machines
  So that I can machine any workpiece material with any cutter in my shop safely without losing manual overrides or duplicating tools per machine

  Scenario: Switching to a workpiece material without an authored preset flags the mismatch and upgrades to a physics-derived preset while preserving manual overrides
    Given a project with an operation assigned a cutter whose authored cutting presets do not cover the target workpiece material
    When I apply a manual spindle override, switch the project to the uncovered workpiece material, inspect the preset match summary and Machinability Advisor, apply matching presets, and invoke Undo
    Then the mismatch is reported accurately by both the project preset summary and the Machinability Advisor
    And applying matching presets upgrades the operation to a safe physics-derived cutting preset while preserving the manual spindle override, and Undo restores the prior preset

  Scenario: Saving a physics-derived cutting preset onto a project tool persists cleanly across project save and reload
    Given a project with an operation using a cutter that has no authored cutting preset for the active workpiece material
    When I save the physics-derived cutting preset onto the project tool, save the project file to disk, and reload it
    Then the reloaded project preserves the saved concrete cutting preset as an exact match for the active workpiece material with safe cutting parameters

  Scenario: Cutters from the global tool library remain available across machine switches while prioritizing the active machine's preferred tools
    Given a global tool library containing custom shop cutters alongside built-in machine tool sets
    When I inspect available cutters for an active machine, assign a non-preferred global cutter to an operation, and switch to another machine profile
    Then preferred tools for the active machine are prioritized while non-preferred global cutters remain available to assign across machine switches
