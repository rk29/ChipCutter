@gui @project
Feature: Project Session Guards, Missing Model Recovery, and Viewport Measurement
  As a CNC Machinist
  I want the desktop application to guard unsaved edits on close, let me recover a missing STEP model cleanly, and apply measured face depths directly to an operation's bottom height with Undo
  So that I never lose work accidentally, can recover moved CAD files, and can set cutting depths accurately from viewport measurements

  Scenario: Closing or replacing a project with unsaved edits prompts for confirmation and clears the prompt once saved
    Given an open clean project in the desktop application
    When I edit the project, request to close, save the project to disk, and make another edit followed by confirming discard
    Then unsaved edits trigger the close confirmation prompt, saving clears the unsaved prompt, and confirming discard allows closing without prompting

  Scenario: Recovering a project whose referenced CAD file is missing rebinds existing operations when a replacement model is loaded
    Given a saved project on disk whose referenced STEP model file is missing
    When I open the project and load a replacement STEP model to recover the missing part
    Then the application initially retains the missing part entry for recovery and rebinds the replacement STEP model with its updated path

  Scenario: Measuring the vertical distance between two planar faces in the 3D viewport lets the machinist apply the measured depth to an operation's bottom height with Undo
    Given an open project with a focused operation in the desktop application
    When I activate the viewport measurement tool, pick two parallel planar faces at generated heights, apply the measured depth to the operation's bottom height, and invoke Undo
    Then the measurement tool reports the exact parallel gap and suggested bottom height, applies the depth to the operation's bottom height, and restores the prior height reference on Undo
    And pressing Escape or toggling the measurement shortcut cleanly enters and exits measurement mode
