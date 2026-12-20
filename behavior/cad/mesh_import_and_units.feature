@cad @mesh
Feature: Triangle Mesh Import, Unit Conversion, and Archive Safety
  As a CNC Machinist
  I want triangle mesh imports to convert inch unit overrides into millimeters and reject malformed or unsafe archives with specific error classes
  So that imported meshes have exact dimensions and cannot compromise my workspace

  Scenario: Importing a triangle mesh with an inch unit override converts box dimensions into millimeters
    Given a variable "w_in" with an arbitrary value between 1 and 5
    And a variable "d_in" with an arbitrary value between 1 and 4 that is not equal to $w_in
    And a variable "h_in" with an arbitrary value between 0.25 and 2 that is not equal to $d_in
    And a triangle mesh file of size $w_in by $d_in by $h_in inches on disk
    When I import the triangle-mesh-inch-override
    Then the imported inch-override triangle mesh has bounding dimensions $(w_in * 25.4) by $(d_in * 25.4) by $(h_in * 25.4) mm within geometric tolerance

  Scenario Outline: Importing a <fault> triangle mesh file fails with <error_kind>
    Given a <fault> triangle mesh file on disk
    When I attempt to import the invalid triangle mesh file
    Then importing the invalid triangle mesh fails with <error_kind>

    Examples:
      | fault                       | error_kind                |
      | corrupt-mesh-archive        | archive-parse-error       |
      | path-traversal-mesh-archive | unsafe-archive-path-error |
