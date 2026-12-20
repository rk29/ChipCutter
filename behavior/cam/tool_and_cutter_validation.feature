@cam @tools @validation
Feature: Tool Geometry and Operation Cutter Compatibility Validation
  As a CNC Machinist
  I want invalid cutter dimensions and incompatible cutter assignments caught before machining
  So that unsafe or physically impossible tool setups cannot generate toolpaths

  Scenario Outline: Defining a cutter with <dimension_fault> fails project validation
    Given a project whose tool library contains a cutter with <dimension_fault>
    When I validate the project
    Then project validation reports invalid-cutter-dimensions CAM error

    Examples:
      | dimension_fault             |
      | negative-diameter           |
      | stickout-shorter-than-flutes |
      | oversized-corner-radius     |
      | invalid-drill-point-angle   |

  Scenario Outline: Assigning an incompatible <cutter> to a <operation> operation is rejected during validation and generation
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a <operation> operation with a <cutter> cutter
    When I validate the project
    And I attempt to generate toolpaths for the setup
    Then project validation reports incompatible-cutter-for-operation CAM error
    And toolpath generation fails with an incompatible-cutter CAM error

    Examples:
      | operation           | cutter        |
      | v-carve             | flat-endmill  |
      | helical-thread-mill | flat-endmill  |
      | 2d-pocket           | twist-drill   |
