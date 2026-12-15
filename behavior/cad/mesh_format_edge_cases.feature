@cad @mesh
Feature: Triangle Mesh Format Edge Cases, Relative Indices, Mirrored Assemblies, and Rejection
  As a CNC Machinist
  I want ASCII and solid-prefixed binary STL meshes, OBJ meshes with unit comments and relative face indices, and nested 3MF assemblies with mirrored components to import accurately while malformed or unsafe mesh files are rejected cleanly
  So that triangle meshes from diverse CAD and mesh tools import with trustworthy dimensions and safe archive handling

  Scenario: Importing ASCII STL and solid-prefixed binary STL meshes disambiguates formats cleanly
    Given an ASCII STL mesh file and a binary STL mesh file starting with a solid header on disk
    When I import the ascii-stl-block
    And I import the binary-stl-solid-header
    Then both imported STL meshes preserve their generated bounding dimensions within geometric tolerance

  Scenario: Importing an OBJ mesh with unit header comments and negative relative face indices scales and builds geometry accurately
    Given an OBJ mesh file on disk declaring inch unit header comments and negative relative face indices
    When I import the obj-unit-comment-relative
    Then the imported model bounds match the generated dimensions within geometric tolerance

  Scenario: Importing a nested 3MF assembly with mirrored components preserves assembly placement and outward face orientation
    Given a 3MF assembly file on disk containing nested components with a mirrored component transform
    When I import the 3mf-mirrored-nested-assembly
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And the mirrored 3MF assembly component preserves outward-facing surface orientation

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

  Scenario: Importing a minimal 3MF archive without relationships or build items falls back to model units and top-level objects
    Given a minimal 3MF archive on disk without relationships or build items declaring meter units
    When I import the minimal-3mf-meter-fallback
    Then the imported model bounds match the generated dimensions within geometric tolerance

  Scenario: Rejecting malformed STL, OBJ, and unsupported mesh format files cleanly
    Given non-finite-binary-stl on disk
    And malformed-ascii-stl-vertex on disk
    And invalid-ascii-stl-float on disk
    And non-finite-ascii-stl-vertex on disk
    And empty-ascii-stl-facets on disk
    And malformed-obj-vertex on disk
    And non-finite-obj-vertex on disk
    And unsupported-mesh-extension on disk
    When I attempt to import each invalid mesh file
    Then attempting to import rejects the non-finite-binary-stl with a clear error
    And attempting to import rejects the malformed-ascii-stl-vertex with a clear error
    And attempting to import rejects the invalid-ascii-stl-float with a clear error
    And attempting to import rejects the non-finite-ascii-stl-vertex with a clear error
    And attempting to import rejects the empty-ascii-stl-facets with a clear error
    And attempting to import rejects the malformed-obj-vertex with a clear error
    And attempting to import rejects the non-finite-obj-vertex with a clear error
    And attempting to import rejects the unsupported-mesh-extension with a clear error

  Scenario: Rejecting malformed 3MF containers, transform matrices, and object references cleanly
    Given corrupt-3mf-zip on disk
    And missing-model-3mf on disk
    And invalid-3mf-transform on disk
    And cyclic-component-3mf on disk
    And missing-3mf-object-ref on disk
    And out-of-bounds-3mf-triangle on disk
    And empty-triangles-3mf on disk
    And malformed-3mf-vertex-xml on disk
    When I attempt to import each invalid mesh file
    Then attempting to import rejects the corrupt-3mf-zip with a clear error
    And attempting to import rejects the missing-model-3mf with a clear error
    And attempting to import rejects the invalid-3mf-transform with a clear error
    And attempting to import rejects the cyclic-component-3mf with a clear error
    And attempting to import rejects the missing-3mf-object-ref with a clear error
    And attempting to import rejects the out-of-bounds-3mf-triangle with a clear error
    And attempting to import rejects the empty-triangles-3mf with a clear error
    And attempting to import rejects the malformed-3mf-vertex-xml with a clear error

  Scenario: Rejecting 3MF XML files with missing identifiers, invalid numeric attributes, non-UTF-8 payloads, or backslash archive paths cleanly
    Given invalid-3mf-vertex-float on disk
    And non-finite-3mf-vertex on disk
    And missing-3mf-triangle-attr on disk
    And invalid-3mf-triangle-index on disk
    And missing-3mf-object-id on disk
    And invalid-3mf-object-id on disk
    And non-utf8-3mf-model on disk
    And backslash-unsafe-3mf on disk
    When I attempt to import each invalid mesh file
    Then attempting to import rejects the invalid-3mf-vertex-float with a clear error
    And attempting to import rejects the non-finite-3mf-vertex with a clear error
    And attempting to import rejects the missing-3mf-triangle-attr with a clear error
    And attempting to import rejects the invalid-3mf-triangle-index with a clear error
    And attempting to import rejects the missing-3mf-object-id with a clear error
    And attempting to import rejects the invalid-3mf-object-id with a clear error
    And attempting to import rejects the non-utf8-3mf-model with a clear error
    And attempting to import rejects the backslash-unsafe-3mf with a clear error
