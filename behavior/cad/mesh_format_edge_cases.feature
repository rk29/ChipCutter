@cad @mesh
Feature: Triangle Mesh Format Edge Cases, Relative Indices, Mirrored Assemblies, and Rejection
  As a CNC Machinist
  I want ASCII and solid-prefixed binary STL meshes, OBJ meshes with unit comments and relative face indices, and nested 3MF assemblies with mirrored components to import accurately while malformed or unsafe mesh files are rejected cleanly
  So that triangle meshes from diverse CAD and mesh tools import with trustworthy dimensions and safe archive handling

  @ignore
  Scenario: Importing ASCII STL and solid-prefixed binary STL meshes disambiguates formats cleanly
    Given an ASCII STL mesh file and a binary STL mesh file starting with a solid header on disk
    When I import the ascii-stl-block
    And I import the binary-stl-solid-header
    Then both imported STL meshes preserve their generated bounding dimensions within geometric tolerance

  @ignore
  Scenario: Importing an OBJ mesh with unit header comments and negative relative face indices scales and builds geometry accurately
    Given an OBJ mesh file on disk declaring inch unit header comments and negative relative face indices
    When I import the obj-unit-comment-relative
    Then the imported model bounds match the generated dimensions within geometric tolerance

  @ignore
  Scenario: Importing a nested 3MF assembly with mirrored components preserves assembly placement and outward face orientation
    Given a 3MF assembly file on disk containing nested components with a mirrored component transform
    When I import the 3mf-mirrored-nested-assembly
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And the mirrored 3MF assembly component preserves outward-facing surface orientation

  @ignore
  Scenario: Rejecting truncated binary STL, unsafe-path 3MF, empty mesh, and invalid OBJ face-index files cleanly
    Given truncated-binary-stl on disk
    And unsafe-path-3mf on disk
    And empty-mesh-file on disk
    And corrupt-obj-face-index on disk
    When I attempt to import each invalid mesh file
    Then attempting to import rejects the truncated-binary-stl with a clear error
    And attempting to import rejects the unsafe-path-3mf with a clear error
    And attempting to import rejects the empty-mesh-file with a clear error
    And attempting to import rejects the corrupt-obj-face-index with a clear error
