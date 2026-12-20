@gui @project
Feature: Project Session Guards, Missing Model Recovery, and Viewport Measurement
  As a CNC Machinist
  I want the desktop application to guard unsaved edits on close, let me recover a missing STEP model cleanly, and apply measured face depths directly to an operation's bottom height with Undo
  So that I never lose work accidentally, can recover moved CAD files, and can set cutting depths accurately from viewport measurements

  Scenario: Requesting to close a project with unsaved edits triggers the close confirmation prompt
    Given an open clean project in the desktop application
    When I edit the open project in the desktop application
    And I request to close the desktop application
    Then unsaved edits trigger the close confirmation prompt

  Scenario: Saving an edited project clears the unsaved close confirmation prompt
    Given an open clean project in the desktop application
    And the open project has unsaved edits in the desktop application
    When I save the open project to disk in the desktop application
    Then saving the project clears the unsaved close confirmation prompt

  Scenario: Confirming discard on an edited project allows closing without prompting again
    Given an open clean project in the desktop application
    And the open project has unsaved edits in the desktop application
    When I confirm discarding unsaved changes on close
    Then confirming discard allows closing without prompting again

  Scenario: Recovering a project whose referenced CAD file is missing rebinds existing operations when a replacement model is loaded
    Given a saved project on disk whose referenced STEP model file is missing
    When I open the project with the missing STEP model in the desktop application
    And I load a replacement STEP model to recover the missing part
    Then the desktop application initially retains the missing part entry for recovery
    And loading the replacement STEP model updates the model path and rebinds existing operations without NeedsRepick

  Scenario: Measuring two parallel planar faces reports the perpendicular gap and applies the measured depth to operation bottom height
    Given an open project with a focused operation in the desktop application
    And the viewport measurement tool is active
    When I pick two parallel planar faces at generated heights in the 3D viewport
    And I apply the measured depth to the focused operation's bottom height
    Then the measurement tool reports the exact parallel gap and suggested bottom height
    And applying the measured depth updates the operation's bottom height to the measured floor

  Scenario: Undoing an applied measured bottom height restores the operation's prior height reference
    Given an open project with a focused operation in the desktop application
    And a measured planar face depth has been applied to the focused operation's bottom height
    When I invoke undo
    Then undo restores the operation's prior bottom height reference

  Scenario: Clearing a measurement and pressing Escape or the measurement shortcut toggles measurement mode
    Given an open project with a focused operation in the desktop application
    And two parallel planar faces have been measured in the 3D viewport
    When I clear the measurement and toggle measurement mode with keyboard shortcuts
    Then pressing Escape exits measurement mode and the measurement shortcut toggles it on and off
