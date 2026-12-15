@project
Feature: Built-In Sample and Tutorial Project Catalog Coverage
  As a CNC Machinist
  I want every built-in sample and tutorial project across every machining category to open and validate cleanly, and representative built-in sample projects from each category to generate valid toolpaths cleanly
  So that learning examples and starter projects work reliably out of the box

  Scenario: Opening all built-in sample projects across 2D milling, 3D surfacing, 4-axis rotary, V-carve inlay, and workholding categories validates with zero errors
    Given the built-in sample project catalog is available
    When I open all 2d-milling built-in sample projects
    And I open all 3d-surfacing built-in sample projects
    And I open all 4-axis-rotary built-in sample projects
    And I open all vcarve-inlay built-in sample projects
    And I open all workholding-wizards built-in sample projects
    And I validate the opened built-in sample projects
    Then every opened built-in sample project validates with zero errors

  Scenario: Generating toolpaths for a representative built-in sample project from each machining category produces valid toolpaths for every opened project
    Given the built-in sample project catalog is available
    When I open a representative 2d-milling built-in sample project
    And I open a representative 3d-surfacing built-in sample project
    And I open a representative 4-axis-rotary built-in sample project
    And I open a representative vcarve-inlay built-in sample project
    And I open a representative workholding-wizards built-in sample project
    And I generate toolpaths for the opened built-in sample projects
    Then every opened built-in sample project generates valid toolpaths cleanly

  Scenario: Opening all built-in 2D and 3D tutorial projects loads setups, tools, and operations with clean validation
    Given the built-in sample project catalog is available
    When I open all built-in 2D and 3D tutorial projects
    And I validate the opened built-in sample projects
    Then every opened built-in sample project validates with zero errors
    And every opened built-in tutorial project preserves its configured setups, tools, and operations
