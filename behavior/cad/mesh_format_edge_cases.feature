@cad @mesh
Feature: Triangle Mesh Format Edge Cases, Relative Indices, Mirrored Assemblies, and Rejection
  As a CNC Machinist
  I want ASCII and solid-prefixed binary STL meshes, OBJ meshes with unit comments and relative face indices, and nested 3MF assemblies with mirrored components to import with exact dimensions while malformed or unsafe mesh files fail with specific error classes
  So that triangle meshes from diverse CAD and mesh tools import with trustworthy dimensions and safe archive handling

  Scenario: Importing an ASCII STL mesh preserves its format classification and bounding dimensions
    Given a variable "w" with an arbitrary value between 24 and 56
    And a variable "d" with an arbitrary value between 18 and 42 that is not equal to $w
    And a variable "h" with an arbitrary value between 8 and 20 that is not equal to $d
    And an ASCII STL box mesh file of size $w by $d by $h mm on disk
    When I import the ascii-stl-block
    Then the imported ASCII STL mesh has bounding dimensions $w by $d by $h mm within geometric tolerance

  Scenario: Importing a binary STL mesh starting with a solid header disambiguates binary format and preserves bounding dimensions
    Given a variable "w" with an arbitrary value between 30 and 62
    And a variable "d" with an arbitrary value between 20 and 44 that is not equal to $w
    And a variable "h" with an arbitrary value between 10 and 24 that is not equal to $d
    And a solid-prefixed binary STL box mesh file of size $w by $d by $h mm on disk
    When I import the binary-stl-solid-header
    Then the imported binary STL mesh has bounding dimensions $w by $d by $h mm within geometric tolerance

  Scenario: Importing an OBJ mesh with inch unit header comments and negative relative face indices converts bounds to millimeters
    Given a variable "w_in" with an arbitrary value between 1.25 and 3
    And a variable "d_in" with an arbitrary value between 1 and 2.5 that is not equal to $w_in
    And a variable "h_in" with an arbitrary value between 0.5 and 1.5 that is not equal to $d_in
    And an OBJ mesh file of size $w_in by $d_in by $h_in inches on disk declaring inch unit header comments and negative relative face indices
    When I import the obj-unit-comment-relative
    Then the imported inch-declared OBJ mesh has bounding dimensions $(w_in * 25.4) by $(d_in * 25.4) by $(h_in * 25.4) mm within geometric tolerance

  Scenario: Importing a nested 3MF assembly with mirrored components preserves assembly placement and outward face orientation
    Given a 3MF assembly file on disk containing nested components with a mirrored component transform
    When I import the 3mf-mirrored-nested-assembly
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And the mirrored 3MF assembly component preserves outward-facing surface orientation

  Scenario: Importing a minimal 3MF archive without relationships or build items falls back to meter units and top-level objects
    Given a variable "w_mm" with an arbitrary value between 30 and 70
    And a variable "d_mm" with an arbitrary value between 20 and 50 that is not equal to $w_mm
    And a variable "h_mm" with an arbitrary value between 10 and 25 that is not equal to $d_mm
    And a minimal meter-unit 3MF archive of size $w_mm by $d_mm by $h_mm mm without relationships or build items on disk
    When I import the minimal-3mf-meter-fallback
    Then the imported meter-unit 3MF mesh has bounding dimensions $w_mm by $d_mm by $h_mm mm within geometric tolerance

  Scenario Outline: Importing an invalid STL mesh <fixture> fails with <error_class>
    Given <fixture> on disk
    When I attempt to import the <fixture> invalid mesh file
    Then importing the invalid mesh fails with <error_class>

    Examples:
      | fixture                    | error_class      |
      | truncated-binary-stl       | mesh-parse-error |
      | empty-mesh-file            | empty-input      |
      | non-finite-binary-stl      | mesh-parse-error |
      | malformed-ascii-stl-vertex | mesh-parse-error |
      | invalid-ascii-stl-float    | mesh-parse-error |
      | non-finite-ascii-stl-vertex| mesh-parse-error |
      | empty-ascii-stl-facets     | mesh-parse-error |

  Scenario Outline: Importing an invalid OBJ or unsupported mesh <fixture> fails with <error_class>
    Given <fixture> on disk
    When I attempt to import the <fixture> invalid mesh file
    Then importing the invalid mesh fails with <error_class>

    Examples:
      | fixture                    | error_class             |
      | corrupt-obj-face-index     | mesh-parse-error        |
      | malformed-obj-vertex       | mesh-parse-error        |
      | non-finite-obj-vertex      | mesh-parse-error        |
      | unsupported-mesh-extension | unsupported-mesh-format |

  Scenario Outline: Importing a malformed 3MF container or reference <fixture> fails with <error_class>
    Given <fixture> on disk
    When I attempt to import the <fixture> invalid mesh file
    Then importing the invalid mesh fails with <error_class>

    Examples:
      | fixture                  | error_class         |
      | unsafe-path-3mf          | unsafe-archive-path |
      | corrupt-3mf-zip          | mesh-parse-error    |
      | missing-model-3mf        | mesh-parse-error    |
      | invalid-3mf-transform    | mesh-parse-error    |
      | cyclic-component-3mf     | mesh-parse-error    |
      | missing-3mf-object-ref   | mesh-parse-error    |
      | out-of-bounds-3mf-triangle| mesh-parse-error   |
      | empty-triangles-3mf      | mesh-parse-error    |
      | malformed-3mf-vertex-xml | mesh-parse-error    |

  Scenario Outline: Importing a malformed 3MF XML attribute or encoding <fixture> fails with <error_class>
    Given <fixture> on disk
    When I attempt to import the <fixture> invalid mesh file
    Then importing the invalid mesh fails with <error_class>

    Examples:
      | fixture                   | error_class         |
      | invalid-3mf-vertex-float  | mesh-parse-error    |
      | non-finite-3mf-vertex     | mesh-parse-error    |
      | missing-3mf-triangle-attr | mesh-parse-error    |
      | invalid-3mf-triangle-index| mesh-parse-error    |
      | missing-3mf-object-id     | mesh-parse-error    |
      | invalid-3mf-object-id     | mesh-parse-error    |
      | non-utf8-3mf-model        | mesh-parse-error    |
      | backslash-unsafe-3mf      | unsafe-archive-path |
