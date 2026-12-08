@cam @tools @validation
Feature: Tool Geometry and Operation Cutter Compatibility Validation
  As a CNC Machinist
  I want invalid cutter dimensions and incompatible cutter assignments caught before machining
  So that unsafe or physically impossible tool setups cannot generate toolpaths

  Scenario: Defining a cutter with invalid physical dimensions fails project validation
    Given a project whose tool library contains cutters with invalid physical dimensions
    When I validate the project
    Then project validation reports a validation error

  Scenario: Assigning an incompatible cutter type to a machining operation is rejected with a clear error
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a v-carve operation with a flat-endmill cutter
    And a helical-thread-mill operation with a flat-endmill cutter
    And a 2d-pocket operation with a twist-drill cutter
    When I validate the project
    And I attempt to generate toolpaths for the setup
    Then project validation reports a validation error
    And toolpath generation fails with an actionable error
