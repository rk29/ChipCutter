@setups @heights
Feature: Operation Z Height Hierarchy Validation
  As a CNC Machinist
  I want inverted operation Z height planes to be rejected before toolpath generation
  So that unsafe clearance, retract, feed, top, or bottom height inversions cannot generate dangerous toolpaths

  Scenario: Configuring inverted operation Z height planes fails before toolpath generation
    Given a setup with a 3D part model and a machining operation
    When I invert an operation Z height plane order
    And I validate the project
    And I attempt to generate toolpaths for the setup
    Then project validation rejects the inverted Z height planes
    And toolpath generation fails before producing a toolpath
