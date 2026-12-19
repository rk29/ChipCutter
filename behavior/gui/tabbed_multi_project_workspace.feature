@gui @workspace
Feature: Tabbed Multi-Project Desktop Workspace
  As a CNC Machinist
  I want ChipCutter to display the Welcome screen directly in the main window whenever no project tabs are open, open projects in separate workspace tabs with isolated selections, undo history, and 3D viewport geometry, avoid duplicate tabs for already open files, close individual or all tabs safely with unsaved-change prompts returning to the Welcome screen when the final tab closes, and keep the tab bar readable across themes
  So that I can start jobs directly from the main window and switch smoothly between active jobs without losing unsaved edits or mixing workspace state

  @ignore
  Scenario: Launching with no open project shows the Welcome screen directly in the main window and opening a project creates the first workspace tab
    Given a freshly launched desktop workspace with no open project tabs
    When I inspect the main window before opening a project
    And I open a saved project file from the main window
    Then the main window displays the Welcome screen directly with no separate Welcome dialog when no project tabs are open
    And opening the project creates the first workspace tab and enters the project workspace

  @ignore
  Scenario: Opening multiple projects creates separate workspace tabs and switching between them isolates active selection, undo history, and 3D viewport geometry
    Given a freshly launched desktop workspace with no open project tabs
    When I open a first saved project file into the workspace
    And I open a second saved project file in a new workspace tab
    And I edit and select distinct items in each project tab and switch between tabs
    Then each open project appears in its own workspace tab
    And switching between open workspace tabs isolates each tab's active selection, undo history, and 3D viewport geometry

  @ignore
  Scenario: Re-opening an already open project focuses its existing workspace tab instead of creating a duplicate tab
    Given an open desktop workspace with two distinct saved projects open in separate workspace tabs
    When I open the first project file again from the desktop workspace
    Then the desktop workspace focuses the existing tab for that project without opening a duplicate tab

  @ignore
  Scenario: Closing a clean tab closes it immediately, closing a tab with unsaved changes prompts to save, discard, or cancel, and closing the final open tab returns the main window to the Welcome screen
    Given an open desktop workspace with a clean project tab and two edited project tabs with unsaved changes
    When I close the clean project tab
    And I request to close an edited project tab and cancel the confirmation prompt
    And I request to close an edited project tab and choose discard at the confirmation prompt
    And I request to close the remaining edited project tab and choose save at the confirmation prompt
    Then closing the clean project tab closes it immediately without prompting
    And canceling preserves the edited project tab while discarding and saving each close their edited tab safely
    And closing the final open project tab returns the main window to the Welcome screen with no open tabs

  @ignore
  Scenario: Closing all open tabs guides unsaved tabs safely, returns the main window to the Welcome screen, and keeps the tab bar height-stable without missing glyphs across Light and Dark themes
    Given an open desktop workspace with multiple open project tabs including unsaved changes
    When I inspect the workspace project tab bar in light theme
    And I inspect the workspace project tab bar in dark theme
    And I choose to close all open project tabs and resolve the unsaved tab confirmation
    Then the workspace project tab bar maintains a stable height with zero missing glyphs across themes
    And closing all open project tabs closes every tab safely and returns the main window to the Welcome screen with no open tabs
