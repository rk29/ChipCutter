@gui @project
Feature: Project Session Guards, Missing Model Recovery, and Viewport Measurement
  As a CNC Machinist
  I want the desktop application to guard unsaved edits on close, let me recover a missing STEP model cleanly, and apply measured face depths directly to an operation's bottom height with Undo
  So that I never lose work accidentally, can recover moved CAD files, and can set cutting depths accurately from viewport measurements

  Scenario: Closing or replacing a project with unsaved edits prompts for confirmation and clears the prompt once saved
    Given an open clean project in the desktop application
    When I edit the open project in the desktop application
    And I request to close the desktop application
    And I save the open project to disk in the desktop application
    And I edit the open project in the desktop application
    And I confirm discarding unsaved changes on close
    Then unsaved edits trigger the close confirmation prompt
    And saving the project clears the unsaved close confirmation prompt
    And confirming discard allows closing without prompting again

  Scenario: Recovering a project whose referenced CAD file is missing rebinds existing operations when a replacement model is loaded
    Given a saved project on disk whose referenced STEP model file is missing
    When I open the project with the missing STEP model in the desktop application
    And I load a replacement STEP model to recover the missing part
    Then the desktop application initially retains the missing part entry for recovery
    And loading the replacement STEP model updates the model path and rebinds existing operations cleanly

  Scenario: Measuring the vertical distance between two planar faces in the 3D viewport lets the machinist apply the measured depth to an operation's bottom height with Undo
    Given an open project with a focused operation in the desktop application
    When I activate the viewport measurement tool
    And I pick two parallel planar faces at generated heights in the 3D viewport
    And I apply the measured depth to the focused operation's bottom height
    And I undo applying the measured bottom height in the desktop application
    And I clear the measurement and toggle measurement mode with keyboard shortcuts
    Then the measurement tool reports the exact parallel gap and suggested bottom height
    And applying the measured depth updates the operation's bottom height to the measured floor
    And undoing restores the operation's prior bottom height reference
    And pressing Escape or toggling the measurement shortcut cleanly enters and exits measurement mode
