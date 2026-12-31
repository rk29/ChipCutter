@sketches @dxf
Feature: Non-Uniform Sketch Scaling, DXF Block Imports, Healing Diagnostics, and Typography Primitives
  As a CNC Machinist
  I want non-uniform XY sketch scaling, custom-pivot transforms, DXF block and layer imports, gap-healing diagnostics, and advanced typography and rounded primitives to produce exact 2D geometry and explicit transform diagnostics
  So that imported drawings and parametric sketches transform predictably without silent distortion

  Scenario: Non-uniform XY scaling transforms a sketch circle and arc into exact elliptical polyline bounds
    Given a variable "sx" with an arbitrary value between 1.2 and 1.9
    And a variable "sy" with an arbitrary value between 2.2 and 3.1 that is not equal to $sx
    And a pure-2d sketch containing a circle and a circular arc
    When I apply non-uniform XY scale $sx by $sy to the sketch layer
    Then the transformed sketch layer width scales by $sx and height scales by $sy

  Scenario Outline: Sketch group transform with <anchor> pivot positions geometry as expected
    Given a pure-2d sketch containing an offset rectangle for pivot transform
    When I rotate the sketch layer around the <anchor> pivot
    Then the rotated sketch layer bounds match the <anchor> pivot transform

    Examples:
      | anchor       |
      | origin       |
      | group-center |
      | custom-point |

  Scenario Outline: Sketch group transform rejects single-fault <fault>
    Given a sketch transform setup configured for single fault <fault>
    When I attempt to apply the faulty sketch group transform
    Then the sketch group transform reports the <fault> error

    Examples:
      | fault                        |
      | empty-layer                  |
      | invalid-zero-scale           |
      | conflicting-fit-dimensions   |
      | invalid-fit-dimension        |
      | zero-extent-for-fit          |
      | unsupported-non-uniform-scale|

  Scenario Outline: DXF import handles <fixture> geometry, units, and healing diagnostics
    Given a DXF vector drawing fixture for <fixture>
    When I import the extended DXF vector fixture for <fixture>
    Then the imported DXF sketch matches the <fixture> geometry and diagnostic expectations

    Examples:
      | fixture                        |
      | rotated-insert-block           |
      | arrayed-insert-block           |
      | non-uniform-scaled-insert      |
      | selective-layer-filter         |
      | mirrored-ocs-arc               |
      | over-180-deg-arc-and-nurbs     |
      | imperial-and-cm-units          |
      | duplicate-and-open-chain-heal  |

  Scenario Outline: Sketch typography and parametric primitives generate valid contours for <kind>
    Given a pure-2d setup with rectangular-box stock
    When I generate the extended sketch primitive or typography <kind>
    Then the generated <kind> contours match their expected curve and region structure

    Examples:
      | kind                              |
      | kerned-welded-ttf                 |
      | mirrored-ttf                      |
      | hershey-serif-text                |
      | rounded-rectangle-and-slot        |
      | inscribed-and-circumscribed-poly  |
