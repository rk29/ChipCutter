@cad @mesh
Feature: Extended 3MF and OBJ Mesh Formats, Archive Safety, and Binary STL Stock Export
  As a CNC Machinist
  I want 3MF models with native unit declarations, multi-object transform assemblies, and OBJ polygon meshes to import with accurate dimensions while oversized 3MF archives are rejected and exported binary STL stock meshes round-trip cleanly
  So that multi-part mesh assemblies import faithfully and simulated stock meshes can be reused across shop workflows

  @ignore
  Scenario: Importing 3MF models with native unit declarations, multi-object transform assemblies, and OBJ polygon meshes preserves accurate part dimensions
    Given mesh files on disk covering native-unit 3MF models, a multi-object 3MF transform assembly, and an OBJ polygon mesh
    When I import the 3mf-native-units
    And I import the 3mf-multi-object
    And I import the obj-ngon-mesh
    Then each imported 3MF and OBJ mesh preserves its generated bounding dimensions and assembly placement within geometric tolerance

  @ignore
  Scenario: Rejecting an oversized 3MF archive safely while round-tripping exported binary STL stock meshes with preserved bounds
    Given 3mf-oversized-archive on disk
    And a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I attempt to import the invalid file
    And I generate toolpaths for the setup
    And I run setup stock simulation and export the remaining stock mesh as binary STL
    Then attempting to import rejects the 3mf-oversized-archive with a clear error
    And re-importing the exported binary STL stock mesh preserves its bounding dimensions within geometric tolerance
