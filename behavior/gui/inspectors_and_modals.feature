@inspector
Feature: Desktop Operation, Setup, and Sketch Inspectors and Configuration Dialogs
  As a CNC Machinist
  I want all Operation, Setup, and Sketch Inspector tabs plus Tool Library, Machine Manager, Post-Processor, Settings, Project Properties, workholding wizard, and import dialogs to edit project state cleanly with Undo support
  So that every interactive CAM configuration workflow in the desktop interface is dependable and reversible

  @ignore @gui
  Scenario: Editing 2.5D and specialty strategy pass tabs in the Operation Inspector invalidates toolpaths and reverts cleanly on Undo
    Given an open desktop workspace
    And a workspace project containing 2.5D and specialty machining operations
    When I inspect the passes-25d-and-specialty tab for the active operation
    And I invoke undo
    Then editing 2.5D and specialty pass settings marks affected operations as needing regeneration
    And undo-restores the prior project-state

  @ignore @gui
  Scenario: Editing 3D surface and 4-axis rotary pass tabs in the Operation Inspector updates parameters and reverts cleanly on Undo
    Given an open desktop workspace
    And a workspace project containing 3D surfacing and 4-axis rotary operations
    When I inspect the passes-3d-and-rotary tab for the active operation
    And I invoke undo
    Then editing 3D surface and 4-axis rotary pass settings updates the operation parameters cleanly
    And undo-restores the prior project-state

  @ignore @gui
  Scenario: Navigating Operation Inspector tool, geometry, heights, linking, avoidance, and Machinability Advisor one-click fix tabs updates the operation cleanly
    Given an open desktop workspace
    And a workspace project containing an operation with a machinability hazard
    When I run the Machinability Advisor on the setup
    And I inspect the op-shared-tabs-and-advisor tab for the active operation
    Then every shared Operation Inspector tab renders stably and applying the one-click Machinability Advisor fix clears the cutting hazard

  @ignore @gui
  Scenario: Navigating Setup Inspector stock, heights, fixtures, fixture-plate grid, rotary, and part-placement tabs updates setup configuration cleanly
    Given an open desktop workspace
    And a workspace project configured for multi-part, fixture-plate, and rotary setup inspection
    When I inspect the setup-all-tabs tab for the active setup
    Then every Setup Inspector tab renders stably and applies stock, height, fixture, dowel-plate grid, rotary, and part-placement edits cleanly

  @ignore @gui
  Scenario: Managing cutters, geometry, material cutting presets, and tool library import inside the Tool Library dialog persists changes with Undo
    Given an open desktop workspace
    When I open the tool-library dialog in the desktop interface
    And I invoke undo
    Then the Tool Library dialog supports creating, editing, cloning, and deleting cutters, managing material cutting presets, and importing a tool library
    And undo-restores the prior project-state

  @ignore @gui
  Scenario: Machine Manager and Post-Processor dialogs keep built-in profiles read-only while supporting cloning, editing, and deleting custom profiles
    Given an open desktop workspace
    And a built-in read-only machine profile
    And a built-in read-only post-processor profile
    When I open the machine-manager dialog in the desktop interface
    And I open the post-profile-inspector dialog in the desktop interface
    Then built-in machine and post-processor profiles remain read-only while custom cloned profiles can be edited and deleted cleanly

  @ignore @gui
  Scenario: Settings dialog toggles theme, display units, preferences, and automation controls while Project Properties edits project metadata
    Given an open desktop workspace
    When I open the settings dialog in the desktop interface
    And I open the project-properties dialog in the desktop interface
    Then switching dark and light themes, display units, preferences, and automation controls takes effect cleanly alongside updated project properties

  @ignore @gui
  Scenario: Workholding wizard dialogs and Mesh and Vector import dialogs complete configuration workflows cleanly
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I open the flip-jig-wizard dialog in the desktop interface
    And I open the fixture-plate-wizard dialog in the desktop interface
    And I open the soft-jaw-wizard dialog in the desktop interface
    And I open the mesh-import dialog in the desktop interface
    And I open the vector-import dialog in the desktop interface
    Then each workholding wizard dialog and mesh or vector import dialog validates settings and applies its result cleanly

  @ignore @gui
  Scenario: Authoring and editing 2D sketch entities with snapping and construction geometry toggles works cleanly in the Sketch Inspector
    Given an open desktop workspace
    And an open project with sketch in the Project Browser
    When I inspect the sketch-authoring tab for the active sketch
    Then the Sketch Inspector authors snapped 2D entities, edits entity properties, and toggles construction geometry cleanly
