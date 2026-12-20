@project
Feature: Built-In Sample Project Zero-Warning Material and Validation Hygiene
  As a CNC Machinist
  I want every built-in sample project to ship with matching workpiece materials and sound machining parameters
  So that opening built-in examples never triggers distracting material mismatch warnings, validation warnings, or unintended machinability warnings

  Scenario: Opening built-in hardwood V-carve and badge sign samples resolves hardwood workpiece material with zero preset material mismatch warnings
    Given the built-in sample project catalog is available
    When I open the built-in hardwood V-carve and badge sign sample projects
    And I validate the opened built-in sample projects
    Then every opened hardwood sign sample resolves a hardwood workpiece material
    And every opened built-in sample project reports zero material mismatch warnings

  Scenario Outline: Opening <category> built-in sample projects reports zero validation, material, and machinability warnings
    Given the built-in sample project catalog is available
    When I open all <category> built-in sample projects
    And I validate the opened built-in sample projects
    Then every opened built-in sample project reports zero validation warnings
    And every opened built-in sample project reports zero material mismatch warnings
    And every opened built-in sample project reports zero unintended machinability warnings

    Examples:
      | category            |
      | 2d-milling          |
      | 3d-surfacing        |
      | 4-axis-rotary       |
      | vcarve-inlay        |
      | workholding-wizards |
