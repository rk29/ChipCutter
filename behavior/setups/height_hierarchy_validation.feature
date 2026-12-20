@setups @heights
Feature: Operation Z Height Hierarchy Validation
  As a CNC Machinist
  I want inverted operation Z height planes to be rejected before toolpath generation
  So that unsafe clearance, retract, feed, top, or bottom height inversions cannot generate dangerous toolpaths

  Scenario: Validating a setup with inverted operation Z height planes reports a height-hierarchy error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And inverted operation Z height planes
    When I validate the project
    Then project validation reports a inverted-z-height-planes setup error

  Scenario: Attempting to generate toolpaths with inverted operation Z height planes fails before emitting a toolpath
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And inverted operation Z height planes
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with a inverted-z-height-planes error
