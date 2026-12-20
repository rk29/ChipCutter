@project
Feature: Built-In Sample and Tutorial Project Catalog Coverage
  As a CNC Machinist
  I want every built-in sample and tutorial project across every machining category to open and validate with zero errors, and representative built-in sample projects from each category to generate non-empty toolpaths
  So that learning examples and starter projects work out of the box

  Scenario Outline: Opening all <category> built-in sample projects validates with zero errors
    Given the built-in sample project catalog is available
    When I open all <category> built-in sample projects
    And I validate the opened built-in sample projects
    Then every opened built-in sample project validates with zero errors

    Examples:
      | category            |
      | 2d-milling          |
      | 3d-surfacing        |
      | 4-axis-rotary       |
      | vcarve-inlay        |
      | workholding-wizards |

  Scenario Outline: Generating toolpaths for a representative <category> built-in sample produces non-empty toolpaths
    Given the built-in sample project catalog is available
    When I open a representative <category> built-in sample project
    And I generate toolpaths for the opened built-in sample projects
    Then every opened built-in sample project produces non-empty toolpaths with zero generation errors

    Examples:
      | category            |
      | 2d-milling          |
      | 3d-surfacing        |
      | 4-axis-rotary       |
      | vcarve-inlay        |
      | workholding-wizards |

  Scenario: Opening all built-in 2D and 3D tutorial projects loads setups, tools, and operations with zero validation errors
    Given the built-in sample project catalog is available
    When I open all built-in 2D and 3D tutorial projects
    And I validate the opened built-in sample projects
    Then every opened built-in sample project validates with zero errors
    And every opened built-in tutorial project preserves its configured setups, tools, and operations
