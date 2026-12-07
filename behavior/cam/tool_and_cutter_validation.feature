@cam @tools @validation
Feature: Tool Geometry and Operation Cutter Compatibility Validation
  As a CNC Machinist
  I want invalid cutter dimensions and incompatible cutter assignments caught before machining
  So that unsafe or physically impossible tool setups cannot generate toolpaths

  Scenario: Defining a cutter with invalid physical dimensions fails project validation
    Given a project whose tool library contains cutters with invalid physical dimensions
    When I validate the project
    Then project validation fails with clear errors describing each invalid cutter dimension

  Scenario: Assigning an incompatible cutter type to a machining operation is rejected with a clear error
    Given a setup containing machining operations assigned incompatible cutter types
    When I validate the project
    And I attempt to generate toolpaths for the setup
    Then project validation rejects every incompatible cutter assignment with a clear error
    And toolpath generation rejects every incompatible cutter assignment with a clear error
