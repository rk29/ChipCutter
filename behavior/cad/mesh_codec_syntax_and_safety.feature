@cad @mesh
Feature: Triangle Mesh Codec Syntax Variants and Archive Safety Limits
  As a CNC Machinist
  I want OBJ, ASCII STL, and 3MF meshes using comments, UTF-8 BOMs, named objects, quad facets, custom relationships, and namespaced XML to import with exact dimensions while malformed syntax or hostile archives fail with specific error classes
  So that triangle meshes from diverse CAD exporters load predictably and oversized or unsafe 3MF archives are blocked before exhausting memory

  Scenario: Importing an OBJ mesh with UTF-8 BOM, named object, inline comments, and centimeter unit header preserves dimensions
    Given a variable "w_cm" with an arbitrary value between 3 and 7
    And a variable "d_cm" with an arbitrary value between 2 and 6 that is not equal to $w_cm
    And a variable "h_cm" with an arbitrary value between 1 and 3 that is not equal to $d_cm
    And a centimeter OBJ box mesh file of size $w_cm by $d_cm by $h_cm cm with BOM, named object, and inline comments on disk
    When I import the obj-bom-named-cm mesh syntax fixture
    Then the imported syntax mesh has bounding dimensions $(w_cm * 10) by $(d_cm * 10) by $(h_cm * 10) mm within geometric tolerance
    And the imported syntax mesh reports at least 12 triangles

  Scenario: Importing an ASCII STL mesh with UTF-8 BOM, unnamed solid block, and quad facets triangulates dimensions
    Given a variable "w" with an arbitrary value between 26 and 58
    And a variable "d" with an arbitrary value between 20 and 46 that is not equal to $w
    And a variable "h" with an arbitrary value between 8 and 22 that is not equal to $d
    And an unnamed quad-facet ASCII STL box mesh file of size $w by $d by $h mm with UTF-8 BOM on disk
    When I import the ascii-stl-unnamed-quad mesh syntax fixture
    Then the imported syntax mesh has bounding dimensions $w by $d by $h mm within geometric tolerance
    And the imported syntax mesh reports at least 12 triangles

  Scenario: Importing a binary STL whose 80-byte header begins with solid disambiguates cleanly as binary
    Given a variable "w" with an arbitrary value between 24 and 54
    And a variable "d" with an arbitrary value between 18 and 42 that is not equal to $w
    And a variable "h" with an arbitrary value between 10 and 22 that is not equal to $d
    And a binary STL box mesh file of size $w by $d by $h mm whose header starts with solid on disk
    When I import the solid-prefixed-binary-stl mesh syntax fixture
    Then the imported syntax mesh has bounding dimensions $w by $d by $h mm within geometric tolerance
    And the imported syntax mesh reports at least 12 triangles

  Scenario: Importing a 3MF archive with custom relationships target, XML comments, single-quoted attributes, and namespaced tags preserves dimensions
    Given a variable "w" with an arbitrary value between 28 and 64
    And a variable "d" with an arbitrary value between 18 and 48 that is not equal to $w
    And a variable "h" with an arbitrary value between 10 and 24 that is not equal to $d
    And a namespaced single-quoted 3MF box archive of size $w by $d by $h mm with custom relationships and XML comments on disk
    When I import the threemf-custom-rels-namespaced mesh syntax fixture
    Then the imported syntax mesh has bounding dimensions $w by $d by $h mm within geometric tolerance
    And the imported syntax mesh reports at least 12 triangles

  Scenario Outline: Importing an invalid text mesh with <fault> fails with <error_class>
    Given a text mesh file on disk containing the <fault> syntax fault
    When I attempt to import the <fault> text mesh syntax fault file
    Then importing the syntax fault mesh fails with <error_class>

    Examples:
      | fault                       | error_class      |
      | obj-invalid-utf8            | mesh-parse-error |
      | obj-invalid-vertex-y        | mesh-parse-error |
      | obj-invalid-vertex-z        | mesh-parse-error |
      | obj-non-integer-face-index  | mesh-parse-error |
      | obj-zero-face-index         | mesh-parse-error |
      | obj-faceless-vertices       | mesh-parse-error |
      | ascii-stl-non-utf8          | mesh-parse-error |
      | ascii-stl-invalid-y-float   | mesh-parse-error |

  Scenario Outline: Importing a hostile or broken 3MF archive with <fault> fails with <error_class>
    Given a 3MF archive on disk containing the <fault> archive safety fault
    When I attempt to import the <fault> 3MF archive safety fault file
    Then importing the syntax fault mesh fails with <error_class>

    Examples:
      | fault                              | error_class         |
      | threemf-zip-bomb-size              | archive-too-large   |
      | threemf-dag-triangle-cap           | mesh-parse-error    |
      | threemf-absolute-entry-path        | unsafe-archive-path |
      | threemf-curdir-entry-path          | unsafe-archive-path |
      | threemf-broken-component-ref       | mesh-parse-error    |
      | threemf-missing-component-objectid | mesh-parse-error    |
      | threemf-invalid-transform-float    | mesh-parse-error    |
      | threemf-invalid-item-objectid      | mesh-parse-error    |

  Scenario Outline: Importing a mesh file with binary or non-finite fault <fault> fails with <error_class>
    Given a mesh file on disk containing the <fault> binary or bounds fault
    When I attempt to import the <fault> binary or bounds fault file
    Then importing the syntax fault mesh fails with <error_class>

    Examples:
      | fault                       | error_class      |
      | empty-stl                   | empty-input      |
      | truncated-binary-stl-header | mesh-parse-error |
      | truncated-binary-stl-body   | mesh-parse-error |
      | nan-binary-stl-vertex       | mesh-parse-error |
      | nan-ascii-stl-vertex        | mesh-parse-error |
      | empty-obj                   | empty-input      |
      | nan-obj-vertex              | mesh-parse-error |
      | threemf-bad-transform-count | mesh-parse-error |
