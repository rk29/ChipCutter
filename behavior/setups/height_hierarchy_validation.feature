@setups @heights
Feature: Operation Z Height Hierarchy Validation
  As a CNC Machinist
  I want inverted operation Z height planes to be rejected before toolpath generation
  So that unsafe clearance, retract, feed, top, or bottom height inversions cannot generate dangerous toolpaths

  Scenario: Configuring inverted operation Z height planes fails before toolpath generation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I invert an operation Z height plane order
    And I validate the project
    And I attempt to generate toolpaths for the setup
    Then project validation reports validation-error
    And toolpath generation fails with an actionable error
