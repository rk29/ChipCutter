@gui @workholding @sketches
Feature: Interactive Workholding Wizards, Sketch Editor, and Asset Import Modals
  As a CNC Machinist
  I want guided workholding wizards, a full 2D Sketch Inspector, and interactive vector and mesh import dialogs
  So that I can preview registration pins, soft jaws, fixture plates, 2D profiles, typography, and triangle meshes before committing them to my job

  Scenario Outline: Applying the <wizard> workholding wizard previews workholding and adds setups
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    When I open, configure, and apply the <wizard> workholding wizard
    Then the <wizard> workholding wizard stays within 1 px drift across 10 frames, renders its preview banner, adds setups, and closes

    Examples:
      | wizard        |
      | dowel-flip    |
      | soft-jaw      |
      | fixture-plate |

  Scenario Outline: Undoing the <wizard> workholding wizard restores the prior setup count
    Given an open desktop workspace
    And the workspace contains an imported 3D model, a setup, and a cutting operation
    And the <wizard> workholding wizard has been applied to the project
    When I invoke undo
    Then undoing the <wizard> workholding wizard restores the setup count prior to apply

    Examples:
      | wizard        |
      | dowel-flip    |
      | soft-jaw      |
      | fixture-plate |

  Scenario: Inspecting all 2D sketch entity editors, typography modes, snap grid, and construction toggle
    Given an open desktop workspace
    When I inspect all 9 sketch entity editors, toggle controls, and invoke Look At Sketch
    Then all 9 sketch entity editors and 2 typography modes render
    And sketch snap grid, construction role, and Look At Sketch update
    And the Sketch Inspector renders with 0 exotic glyphs

  Scenario: Adding quick sketch primitives and quick CAM operations rebuilds non-empty sketch regions
    Given an open desktop workspace
    When I add 6 quick sketch primitives and create 5 quick CAM operations in the Sketch Inspector
    Then at least 5 quick sketch primitives and 5 quick operations are added
    And rebuilt sketch regions are non-empty
    And quick sketch authoring renders with 0 exotic glyphs

  Scenario Outline: Previewing and committing a <format> asset in its import modal loads geometry
    Given an open desktop workspace
    When I preview and commit a <format> asset in its import modal
    Then the <format> import modal stays within 1 px drift across 10 frames, previews metadata, and commits imported geometry

    Examples:
      | format |
      | vector |
      | mesh   |
