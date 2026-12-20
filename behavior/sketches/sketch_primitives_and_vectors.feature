@sketches @vectors @typography
Feature: Extended 2D Sketch Primitives, Entity Editing, Custom Font Typography, and Complex Vector Imports
  As a CNC Machinist
  I want to author slot, regular-polygon, curved polyline, and linear hole-grid sketch entities, edit or remove them, place custom font outline typography with alignment and spacing, and import complex DXF and SVG drawings
  So that both parametric 2D mechanical layouts and detailed vector artwork turn into clean machinable profiles

  Scenario Outline: Authoring an extended 2D sketch primitive evaluates the expected closed regions and holes
    Given a pure-2d setup with rectangular-box stock
    When I author a <primitive> sketch entity
    Then the sketch evaluates <regions> closed regions and <holes> holes for the <primitive> entity

    Examples:
      | primitive        | regions | holes |
      | slot             | 1       | 0     |
      | regular-polygon  | 1       | 0     |
      | arc-polyline     | 1       | 0     |
      | linear-hole-grid | 4       | 4     |

  Scenario: Moving an authored linear hole-grid sketch entity shifts every evaluated hole coordinate
    Given a variable "dx" with an arbitrary value between 2 and 5
    And a variable "dy" with an arbitrary value between -4 and -1.5
    And a pure-2d setup with rectangular-box stock
    And authored slot, regular-polygon, arc-polyline, and linear-hole-grid sketch entities
    When I move the active sketch entity by $dx mm in X and $dy mm in Y
    Then every evaluated hole in the linear hole grid shifts by $dx mm in X and $dy mm in Y

  Scenario: Removing an authored sketch entity deletes it from the sketch while keeping remaining closed regions intact
    Given a pure-2d setup with rectangular-box stock
    And authored slot, regular-polygon, arc-polyline, and linear-hole-grid sketch entities
    When I remove the active sketch entity
    Then the removed sketch entity is absent and 3 closed regions remain

  Scenario: Generating 2D contour toolpaths across authored extended sketch primitives produces non-empty cutting passes
    Given a pure-2d setup with rectangular-box stock
    And authored slot, regular-polygon, and arc-polyline sketch entities targeted by a 2D contour operation
    When I generate toolpaths for the setup
    Then the 2D contour operation produces a non-empty cutting toolpath across the authored sketch regions

  Scenario: Authoring custom font outline typography supports alignment, rotation, and letter spacing
    Given a pure-2D sketch prepared for lettering
    When I place custom-font outline typography with alignment, rotation, and letter spacing
    Then the custom font outline typography produces aligned, rotated, and spaced closed letter shapes suitable for carving

  Scenario: Attempting to place typography from a corrupt font file fails with a corrupt-font-file error
    Given a pure-2D sketch prepared for lettering
    And a corrupt font file on disk
    When I attempt to place typography using the corrupt font file
    Then typography placement fails with a corrupt-font-file error

  Scenario: Importing a complex DXF drawing with arcs, splines, ellipses, and blocks resolves into closed machinable profiles
    Given a pure-2d setup with rectangular-box stock
    And a complex DXF drawing containing arcs, splines, ellipses, and blocks
    When I import the dxf-arcs-splines-blocks
    Then the imported complex DXF drawing resolves into at least 4 closed machinable profiles

  Scenario: Importing a complex SVG artwork with nested groups and transforms resolves into closed machinable profiles
    Given a pure-2d setup with rectangular-box stock
    And a complex SVG artwork containing nested groups and transforms
    When I import the svg-nested-transforms
    Then the imported nested SVG artwork resolves into at least 2 closed machinable profiles
