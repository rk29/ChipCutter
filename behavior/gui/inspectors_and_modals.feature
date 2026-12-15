@inspector
Feature: Desktop Operation, Setup, and Sketch Inspectors and Configuration Dialogs
  As a CNC Machinist
  I want all Operation, Setup, and Sketch Inspector tabs plus Tool Library, Machine Manager, Post-Processor, Settings, Project Properties, workholding wizard, and import dialogs to edit project state cleanly with Undo support
  So that every interactive CAM configuration workflow in the desktop interface is dependable and reversible

  @gui
  Scenario: Editing 2.5D and specialty strategy pass tabs in the Operation Inspector invalidates toolpaths and reverts cleanly on Undo
    Given an open desktop workspace
    And a workspace project containing 2.5D and specialty machining operations
    When I browse all 2.5D and specialty Operation Inspector Passes tabs and edit the active operation stepdown
    And I invoke undo
    Then editing 2.5D and specialty pass settings marks affected operations as needing regeneration
    And undo-restores the prior project-state

  @gui
  Scenario: Editing 3D surface and 4-axis rotary pass tabs in the Operation Inspector updates parameters and reverts cleanly on Undo
    Given an open desktop workspace
    And a workspace project containing 3D surfacing and 4-axis rotary operations
    When I browse all 3D surface and 4-axis rotary Operation Inspector Passes tabs and edit the active operation stepover
    And I invoke undo
    Then editing 3D surface and 4-axis rotary pass settings updates the operation parameters cleanly
    And undo-restores the prior project-state

  @gui
  Scenario: Navigating Operation Inspector tool, geometry, heights, linking, avoidance, and Machinability Advisor one-click fix tabs updates the operation cleanly
    Given an open desktop workspace
    And a workspace project containing an operation with a machinability hazard
    When I run the Machinability Advisor on the setup
    And I browse all shared Operation Inspector tabs and apply the one-click Machinability Advisor fix
    Then every shared Operation Inspector tab renders stably and applying the one-click Machinability Advisor fix clears the cutting hazard

  @gui
  Scenario: Navigating Setup Inspector stock, heights, fixtures, fixture-plate grid, rotary, and part-placement tabs updates setup configuration cleanly
    Given an open desktop workspace
    And a workspace project configured for multi-part, fixture-plate, and rotary setup inspection
    When I browse all Setup Inspector tabs and update stock, heights, fixture-plate, rotary, and part-placement settings
    Then every Setup Inspector tab renders stably and applies stock, height, fixture, dowel-plate grid, rotary, and part-placement edits cleanly

  @gui
  Scenario: Managing cutters, geometry, material cutting presets, and tool library import inside the Tool Library dialog persists changes with Undo
    Given an open desktop workspace
    When I open the Tool Library dialog
    And I create, edit, clone, delete, add a cutting preset, import a Fusion tool library, and embed a cutter into the project
    And I invoke undo
    Then the Tool Library dialog supports creating, editing, cloning, and deleting cutters, managing material cutting presets, and importing a tool library
    And undo-restores the prior project-state

  @gui
  Scenario: Machine Manager and Post-Processor dialogs keep built-in profiles read-only while supporting cloning, editing, and deleting custom profiles
    Given an open desktop workspace
    And a built-in read-only machine profile
    And a built-in read-only post-processor profile
    When I open the Machine Manager dialog and clone, edit, and delete a custom machine profile
    And I open the Post-Processor Profile dialog and clone, edit, and delete a custom post-processor profile
    Then built-in machine and post-processor profiles remain read-only while custom cloned profiles can be edited and deleted cleanly

  @gui
  Scenario: Settings dialog toggles theme, display units, preferences, and automation controls while Project Properties edits project metadata
    Given an open desktop workspace
    When I open the Application Settings dialog and switch theme, display units, and startup preferences
    And I open the Project Properties dialog and update the project name and workpiece material
    Then switching dark and light themes, display units, preferences, and automation controls takes effect cleanly alongside updated project properties

  @gui
  Scenario: Workholding wizard dialogs and Mesh and Vector import dialogs complete configuration workflows cleanly
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I open and apply the Flip-Jig, Fixture-Plate, and Soft-Jaw workholding wizard dialogs
    And I open the Mesh Import and Vector Import dialogs to validate invalid files and import valid files
    Then each workholding wizard dialog and mesh or vector import dialog validates settings and applies its result cleanly

  @gui
  Scenario: Authoring and editing 2D sketch entities with snapping and construction geometry toggles works cleanly in the Sketch Inspector
    Given an open desktop workspace
    And an open project with sketch in the Project Browser
    When I draw snapped 2D entities in the Sketch Inspector, edit entity properties, and toggle construction geometry
    Then the Sketch Inspector authors snapped 2D entities, edits entity properties, and toggles construction geometry cleanly
