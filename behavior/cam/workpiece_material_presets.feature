@cam @materials
Feature: Workpiece Material Cutting Preset Matching
  As a CNC Machinist
  I want selecting a workpiece material to match the closest cutting preset on each tool and auto-match project operations without overwriting my manual overrides
  So that new and existing operations start with safe material-appropriate feeds and speeds while preserving deliberate shop overrides

  Scenario: Selecting a workpiece material matches the closest cutting preset on a tool and falls back within the same material family
    Given a cutting tool from the starter tool library with presets across multiple material families
    When I match cutting presets for exact built-in workpiece materials
    And I match a cutting preset for a related alloy without an exact preset
    Then each exact built-in material selects its matching cutting preset
    And the related alloy falls back cleanly to a preset in the same material family

  Scenario: Changing the project workpiece material auto-matches cutting presets for new and existing operations while preserving manual overrides
    Given a project configured for an ATC-capable machine with a selected workpiece material
    When I add new standard and adaptive operations to the project
    And I apply a manual spindle override to the operation
    And I switch the project workpiece material and apply matching cutting presets to existing operations
    And I invoke Undo to restore the prior cutting preset
    And I apply matching cutting presets to a mixed project with unmatched and already-matched operations
    Then newly added operations auto-match the active workpiece material preset
    And applying matching presets updates unmatched operations while preserving manual overrides and leaving already-matched operations up to date
    And Undo restores the prior cutting preset
