@gui @history
Feature: Undo and Redo Document History
  As a CNC Machinist
  I want Undo/Redo to restore exact prior project states and clear stale Redo history whenever I make a new edit
  So that I can experiment safely with setups, sketches, and operations without losing work

  Scenario: Undoing and redoing document edits restores prior project states and clears redo history after a new edit
    Given an open project with Undo/Redo document history
    When I perform sequential project edits, undo them, redo an edit, and then apply a new branching edit
    Then Undo and Redo restore each exact prior project state and the new edit clears the remaining Redo history
