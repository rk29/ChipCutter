@gui @workholding @sketches
Feature: Interactive Workholding Wizards, Sketch Editor, and Asset Import Modals
  As a CNC Machinist
  I want guided workholding wizards, a full 2D Sketch Inspector, and interactive vector and mesh import dialogs
  So that I can preview registration pins, soft jaws, fixture plates, 2D profiles, typography, and triangle meshes before committing them to my job

  Scenario: Stepping through the dowel-flip workholding wizard previews registration pins and applies paired setups
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    When I open, configure, and apply the dowel-flip workholding wizard
    Then the dowel-flip workholding wizard preview and applied setups are valid, stable, and undoable

  Scenario: Stepping through the soft-jaw workholding wizard previews contoured jaws and applies a jaw machining setup
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    When I open, configure, and apply the soft-jaw workholding wizard
    Then the soft-jaw workholding wizard preview and applied setups are valid, stable, and undoable

  Scenario: Stepping through the fixture-plate workholding wizard previews grid coordinates and applies multi-setup workholding
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    When I open, configure, and apply the fixture-plate workholding wizard
    Then the fixture-plate workholding wizard preview and applied setups are valid, stable, and undoable

  Scenario: Editing 2D sketch primitives, typography modes, layers, construction flags, and quick operations updates regions cleanly
    Given an open desktop workspace
    When I edit all 2D sketch primitive types, typography modes, layers, construction flags, and quick operations in the Sketch Inspector
    Then every 2D sketch primitive editor, typography control, snap grid, and quick operation updates regions cleanly

  Scenario: Previewing and committing 2D vector drawings and 3D triangle meshes in their import modals loads geometry cleanly
    Given an open desktop workspace
    When I preview and commit a 2D vector drawing and a 3D triangle mesh in their import modals
    Then both import modals maintain stable layout and commit the previewed sketch and 3D mesh into the workspace
