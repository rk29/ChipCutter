@cad @step @geometry
Feature: STEP Model Import Geometric Integrity
  As a CNC Machinist
  I want imported STEP models to preserve exact part bounds and clean cylindrical bores
  So that downstream machining operations match the CAD model without geometric defects

  Scenario: Importing a STEP model with cylindrical bores and counterbores preserves exact vertical bounds and clean holes
    Given a STEP model containing cylindrical through-holes and cylindrical counterbores with generated dimensions
    When I import the STEP model
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And every cylindrical bore and counterbore is closed without stray surface artifacts extending outside the generated part bounds
