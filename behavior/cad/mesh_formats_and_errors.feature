@cad @mesh
Feature: Extended 3MF and OBJ Mesh Formats, Archive Safety, and Binary STL Stock Export
  As a CNC Machinist
  I want 3MF models with native unit declarations, multi-object transform assemblies, and OBJ polygon meshes to import with exact dimensions while oversized 3MF archives are rejected and exported binary STL stock meshes round-trip with preserved bounds
  So that multi-part mesh assemblies import faithfully and simulated stock meshes can be reused across shop workflows

  Scenario Outline: Importing a <mesh_kind> mesh preserves part dimensions and placement
    Given a <mesh_kind> mesh file on disk
    When I import the <mesh_kind>
    Then the imported <mesh_kind> mesh preserves its expected dimensions and placement within geometric tolerance

    Examples:
      | mesh_kind        |
      | 3mf-native-units |
      | 3mf-multi-object |
      | obj-ngon-mesh    |

  Scenario: Importing an oversized 3MF archive fails with archive-size-limit
    Given an oversized 3MF archive exceeding the entry limit on disk
    When I attempt to import the oversized 3MF archive
    Then importing the invalid 3MF archive fails with archive-size-limit

  Scenario: Exporting simulated remaining stock as binary STL round-trips with preserved bounding dimensions
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    When I run setup stock simulation and export the remaining stock mesh as binary STL
    Then re-importing the exported binary STL stock mesh preserves its bounding dimensions within geometric tolerance
