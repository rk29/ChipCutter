@setups @heights
Feature: Operation Z Height Hierarchy Validation
  As a CNC Machinist
  I want inverted operation Z height planes to be rejected before toolpath generation
  So that unsafe clearance, retract, feed, top, or bottom height inversions cannot generate dangerous toolpaths

  Scenario: Configuring inverted operation Z height planes fails before toolpath generation
    Given a setup with a 3D part model
    And a machining operation in the setup
    When I invert an operation Z height plane order
    And I validate the project
    And I attempt to generate toolpaths for the setup
    Then project validation reports a validation error
    And toolpath generation fails with an actionable error
