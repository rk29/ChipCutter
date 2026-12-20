@gui @history
Feature: Undo and Redo Document History
  As a CNC Machinist
  I want Undo/Redo to restore exact prior project states and clear stale Redo history whenever I make a new edit
  So that I can experiment safely with setups, sketches, and operations without losing work

  Scenario: Undoing and redoing sequential project edits restores exact prior project snapshots
    Given an open project with Undo/Redo document history
    And sequential project edits have been applied to the open project
    When I invoke undo
    And I invoke redo
    Then undo-and-redo-restore the prior project-state

  Scenario: Applying a new branching edit after Undo clears the remaining Redo history
    Given an open project with Undo/Redo document history
    And sequential project edits have been applied, undone, and partially redone
    When I apply a new branching edit to the project
    Then the new branching edit clears the remaining Redo history
