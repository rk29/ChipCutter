@gui @workspace
Feature: Tabbed Multi-Project Desktop Workspace
  As a CNC Machinist
  I want ChipCutter to display the Welcome screen directly in the main window whenever no project tabs are open, open projects in separate workspace tabs with isolated selections, undo history, and 3D viewport geometry, avoid duplicate tabs for already open files, close individual or all tabs safely with unsaved-change prompts returning to the Welcome screen when the final tab closes, and keep the tab bar readable across themes
  So that I can start jobs directly from the main window and switch smoothly between active jobs without losing unsaved edits or mixing workspace state

  Scenario: Launching with no open project shows the Welcome screen directly in the main window
    Given a freshly launched desktop workspace with no open project tabs
    When I inspect the main window before opening a project
    Then the main window displays the Welcome screen directly with no separate Welcome dialog when no project tabs are open

  Scenario: Opening a saved project file from the zero-tab main window creates the first workspace tab
    Given a freshly launched desktop workspace with no open project tabs
    When I open a saved project file from the main window
    Then opening the project creates the first workspace tab and enters the project workspace

  Scenario: Switching between open workspace tabs isolates each tab's active selection and 3D viewport geometry
    Given an open desktop workspace with two distinct saved projects open in separate workspace tabs
    When I edit and select distinct items in each project tab and switch between tabs
    Then each open project appears in its own workspace tab
    And switching between open workspace tabs isolates each tab's active selection and 3D viewport geometry

  Scenario: Undoing an edit in one workspace tab leaves the other open project tab intact
    Given an open desktop workspace with two distinct saved projects open in separate workspace tabs
    And distinct edits and selections have been made in each open project tab
    When I invoke undo
    Then the active tab reflects the undone state
    And the other open tab preserves its edit history

  Scenario: Re-opening an already open project focuses its existing workspace tab instead of creating a duplicate tab
    Given an open desktop workspace with two distinct saved projects open in separate workspace tabs
    When I open the first project file again from the desktop workspace
    Then the desktop workspace focuses the existing tab for that project without opening a duplicate tab

  Scenario: Closing a clean project tab closes it immediately without prompting
    Given an open desktop workspace with a clean project tab and two edited project tabs with unsaved changes
    When I close the clean project tab
    Then closing the clean project tab closes it immediately without prompting

  Scenario: Canceling the unsaved changes confirmation preserves an edited project tab
    Given an open desktop workspace with a clean project tab and two edited project tabs with unsaved changes
    When I request to close an edited project tab and cancel the confirmation prompt
    Then canceling the confirmation prompt preserves the edited project tab open

  Scenario: Choosing discard at the unsaved changes confirmation closes an edited project tab without saving
    Given an open desktop workspace with a clean project tab and two edited project tabs with unsaved changes
    When I request to close an edited project tab and choose discard at the confirmation prompt
    Then choosing discard prompts for unsaved changes and closes the edited project tab

  Scenario: Choosing save on the final open edited project tab saves to disk and returns to the Welcome screen
    Given an open desktop workspace with a single edited project tab with unsaved changes
    When I request to close the remaining edited project tab and choose save at the confirmation prompt
    Then choosing save prompts, writes the edited project to disk, and closes the tab
    And closing the final open project tab returns the main window to the Welcome screen with no open tabs

  Scenario Outline: Workspace project tab bar maintains stable height within 1 px and zero exotic glyphs in <theme> theme
    Given an open desktop workspace with multiple open project tabs including unsaved changes
    When I inspect the workspace project tab bar in <theme> theme
    Then the workspace project tab bar maintains height drift within 1 px and zero missing glyphs

    Examples:
      | theme |
      | light |
      | dark  |

  Scenario: Closing all open project tabs prompts for unsaved changes and returns the main window to the Welcome screen
    Given an open desktop workspace with multiple open project tabs including unsaved changes
    When I choose to close all open project tabs and resolve the unsaved tab confirmation
    Then closing all open project tabs closes every tab and returns the main window to the Welcome screen with 0 open tabs
