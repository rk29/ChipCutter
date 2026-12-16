@gui @inspector
Feature: Tool Library Cutter Geometry Profiles, Material Presets, and Project Browser Context Menus
  As a CNC Machinist
  I want to browse and edit every cutter geometry profile and material cutting preset in the Tool Library dialog and invoke Project Browser right-click context menus across setups, operations, sketches, models, fixtures, keep-outs, and tools
  So that managing tooling and organizing CAM hierarchies in the desktop workspace is fast, safe, and reversible

  Scenario: Creating, switching cutter profiles, and inspecting 2D schematics for every cutter shape in the Tool Library updates cutter geometry cleanly
    Given an open desktop workspace
    When I create a custom cutter and cycle through every cutter geometry profile and undercut starter template in the Tool Library dialog
    Then the Tool Library dialog renders geometry controls and 2D cutter schematics cleanly for every cutter profile with stable layout

  Scenario: Filtering tools, cloning built-in cutters, managing derived material presets, and guarding in-use tool deletion in the Tool Library works cleanly
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I switch the Tool Library scope filter to preferred-tools
    And I switch the Tool Library scope filter to custom-tools
    And I switch the Tool Library scope filter to all-tools
    And I search tools, clone a built-in cutter, manage material presets, sync into the project, and confirm deleting an in-use cutter in the Tool Library dialog
    Then the Tool Library filters, preset generator, project sync, and in-use deletion confirmation behave accurately with stable layout

  Scenario: Invoking Project Browser context menus on Project, Models, Sketches, Sketch Entities, Keep-Out Regions, and Tools performs each action cleanly
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    When I invoke Project Browser context menu actions across project root, models, sketches, sketch entities, keep-out regions, and tools
    Then each Project Browser context menu action updates the project or triggers the expected workspace command cleanly

  Scenario: Invoking Project Browser context menus on Setups, Operations, and Fixtures adds, suppresses, reorders, duplicates, and deletes items cleanly
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    When I invoke Project Browser context menu actions across setups, operations, and fixtures
    Then Setup, Operation, and Fixture context menu actions add, suppress, hide, reorder, duplicate, and delete items accurately with Undo support
