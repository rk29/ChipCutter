@sketches @vectors @typography
Feature: Extended 2D Sketch Primitives, Entity Editing, Custom Font Typography, and Complex Vector Imports
  As a CNC Machinist
  I want to author slot, regular-polygon, curved polyline, and linear hole-grid sketch entities, edit or remove them, place custom font outline typography with alignment and spacing, and import complex DXF and SVG drawings
  So that both parametric 2D mechanical layouts and detailed vector artwork turn into clean machinable profiles

  @ignore
  Scenario: Authoring slot, regular-polygon, arc-polyline, and linear hole-grid sketch entities, moving and removing entities, and generating 2D toolpaths succeeds cleanly
    Given a pure-2d setup with rectangular-box stock
    When I author a slot sketch entity
    And I author a regular-polygon sketch entity
    And I author a arc-polyline sketch entity
    And I author a linear-hole-grid sketch entity
    And I move the active sketch entity
    And I remove the active sketch entity
    And I generate toolpaths for the setup
    Then the authored sketch primitives rebuild cleanly after editing and produce valid 2D cutting toolpaths

  @ignore
  Scenario: Authoring custom font outline typography supports alignment, rotation, and letter spacing while rejecting corrupt font files cleanly
    Given a pure-2D sketch prepared for lettering
    And corrupt-font-file on disk
    When I place custom-font outline typography with alignment, rotation, and letter spacing
    And I attempt to import the invalid file
    Then the custom font outline typography produces aligned, rotated, and spaced closed letter shapes suitable for carving
    And attempting to import rejects the corrupt-font-file with a clear error

  @ignore
  Scenario: Importing complex DXF drawings with arcs, splines, ellipses, and blocks and SVG drawings with nested groups and transforms yields machinable profiles
    Given complex DXF and SVG vector artwork files containing arcs, splines, ellipses, blocks, and nested group transforms
    When I import the dxf-arcs-splines-blocks
    And I import the svg-nested-transforms
    And I generate toolpaths for the setup
    Then both the complex DXF drawing and nested SVG artwork resolve into closed machinable profiles
    And every setup operation produces a valid toolpath
