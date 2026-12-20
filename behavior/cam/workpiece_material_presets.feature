@cam @materials
Feature: Workpiece Material Presets and Auto-Matching
  As a CNC Machinist
  I want ChipCutter to match cutting tool presets against the project's workpiece material with family fallback, auto-match new operations, selectively update existing operations while preserving manual overrides, and support Undo
  So that switching workpiece materials updates speeds and feeds safely without losing custom overrides

  Scenario: Selecting an exact built-in workpiece material matches its authored cutting preset
    Given a cutting tool from the starter tool library with presets across multiple material families
    When I match cutting presets for exact-builtin-materials
    Then each exact built-in material selects its matching cutting preset

  Scenario: Selecting a related workpiece alloy falls back to a cutting preset in the same material family
    Given a cutting tool from the starter tool library with presets across multiple material families
    When I match cutting presets for related-alloy-fallback
    Then the related alloy falls back to a preset in the same material family

  Scenario: Adding new operations auto-matches the project's active workpiece material preset
    Given a project configured for an ATC-capable machine with a selected workpiece material
    When I add new standard and adaptive operations to the project
    Then newly added operations auto-match the active workpiece material preset

  Scenario: Switching workpiece material and applying matching presets updates the operation preset while preserving manual overrides
    Given a project configured for an ATC-capable machine with a selected workpiece material
    And standard and adaptive operations with a manual spindle override exist in the project
    When I switch the project workpiece material
    And I apply matching cutting presets to existing operations
    Then the operation uses the updated matching material preset
    And the operation retains its manual spindle override

  Scenario: Applying matching presets to a mixed project updates unmatched operations while leaving already-matched operations up to date
    Given a mixed workpiece-material project with one unmatched operation with manual overrides and one already-matched operation
    When I apply matching cutting presets to existing operations
    Then unmatched operations use the updated matching material presets
    And operations with manual overrides retain their manual overrides
    And already-matched operations remain up to date

  Scenario: Undoing a workpiece material preset update restores the operation's prior cutting preset
    Given a project configured for an ATC-capable machine with a selected workpiece material
    And matching cutting presets were applied after switching the project workpiece material
    When I invoke undo
    Then the operation cutting preset reverts to its prior preset ID
