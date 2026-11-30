@cad @mesh
Feature: Triangle Mesh Import, Unit Conversion, and Archive Safety
  As a CNC Machinist
  I want triangle mesh imports to convert inch unit overrides cleanly into millimeters and reject malformed or unsafe archives
  So that imported meshes have accurate dimensions and cannot compromise my workspace

  Scenario: Importing a triangle mesh with an inch unit override converts dimensions cleanly into millimeters
    Given a triangle mesh file with generated box dimensions in inches
    When I import the triangle mesh with an inch unit override
    Then the imported model part bounds match the generated dimensions converted to millimeters within geometric tolerance

  Scenario: Importing a malformed or path-traversal triangle mesh archive is rejected with a clear error
    Given a malformed or path-traversal triangle mesh archive
    When I attempt to import the triangle mesh archive
    Then the triangle mesh import fails with a clear rejection error
