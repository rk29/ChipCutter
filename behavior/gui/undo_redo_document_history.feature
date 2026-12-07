@gui @history
Feature: Undo and Redo Document History
  As a CNC Machinist
  I want Undo/Redo to restore exact prior project states and clear stale Redo history whenever I make a new edit
  So that I can experiment safely with setups, sketches, and operations without losing work

  Scenario: Undoing and redoing document edits restores prior project states and clears redo history after a new edit
    Given an open project with Undo/Redo document history
    When I perform sequential project edits to the open project
    And I undo the recent project edits
    And I redo the undone project edit
    And I apply a new branching edit to the project
    Then Undo and Redo restore each exact prior project state
    And the new branching edit clears the remaining Redo history
