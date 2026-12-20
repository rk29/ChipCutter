@gui @history
Feature: Undo and Redo Document History
  As a CNC Machinist
  I want Undo/Redo to restore exact prior project states and clear stale Redo history whenever I make a new edit
  So that I can experiment safely with setups, sketches, and operations without losing work

  Scenario: Undoing sequential project edits restores the prior pre-edit project snapshot
    Given an open project with Undo/Redo document history
    And sequential project edits have been applied to the open project
    When I invoke undo
    Then the current project state matches the prior pre-edit snapshot

  Scenario: Redoing an undone project edit re-applies the undone project snapshot
    Given an open project with Undo/Redo document history
    And sequential project edits have been applied and undone on the open project
    When I invoke redo
    Then the current project state matches the re-applied edit snapshot
    And the remaining undone edit stays available on the redo stack

  Scenario: Applying a new branching edit after Undo clears the remaining Redo history
    Given an open project with Undo/Redo document history
    And sequential project edits have been applied, undone, and partially redone
    When I apply a new branching edit to the project
    Then the new branching edit clears the remaining Redo history

  Scenario: Undoing a branching project edit restores the pre-branch project snapshot
    Given an open project with Undo/Redo document history
    And sequential project edits have been applied, undone, and partially redone
    And a new branching edit has been applied to the project
    When I invoke undo
    Then the current project state matches the pre-branch snapshot
