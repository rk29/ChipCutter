@project
Feature: Built-In Sample and Tutorial Project Catalog Coverage
  As a CNC Machinist
  I want representative built-in sample projects across every machining category and built-in 2D and 3D tutorial projects to open, validate, and generate toolpaths cleanly
  So that learning examples and starter projects work reliably out of the box

  @ignore
  Scenario: Opening representative built-in sample projects across 2D milling, 3D surfacing, 4-axis rotary, V-carve inlay, and workholding categories validates and generates toolpaths cleanly
    Given the built-in sample project catalog is available
    When I open the 2d-milling built-in sample project
    And I open the 3d-surfacing built-in sample project
    And I open the 4-axis-rotary built-in sample project
    And I open the vcarve-inlay built-in sample project
    And I open the workholding-wizards built-in sample project
    And I validate the project
    And I generate toolpaths for the setup
    Then project validation reports zero-errors
    And every opened built-in sample project generates valid toolpaths cleanly

  @ignore
  Scenario: Opening representative built-in 2D and 3D tutorial projects loads setups, tools, and operations with clean validation
    Given the built-in sample project catalog is available
    When I open the 2d-and-3d-tutorials built-in sample project
    And I validate the project
    Then project validation reports zero-errors
    And every opened built-in tutorial project preserves its configured setups, tools, and operations
