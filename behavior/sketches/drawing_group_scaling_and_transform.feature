@sketches @vectors
Feature: 2D Drawing Group Scaling, Fitting, and Layer Transforms
  As a Signmaker
  I want to scale, fit, move, center, and rotate multi-shape vector drawings as a single group during import or inside an existing sketch without distorting hole-to-outline spacing
  So that complex plaques, logos, and inlay artwork resize cleanly into machinable carving regions

  @ignore
  Scenario: Scale a multi-shape imported vector drawing containing disjoint contours and circles uniformly around its group center while preserving relative hole-to-outline spacing and regenerating machinable regions
    Given a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours and inner circles
    When I scale the drawing group uniformly around its group center by a generated positive factor
    Then all shapes in the drawing scale uniformly around the group center with preserved relative hole-to-outline spacing
    And the machinable carving regions regenerate cleanly for the scaled drawing

  @ignore
  Scenario: Fit a multi-shape imported vector drawing to a target overall width or height while preserving aspect ratio
    Given a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours
    When I fit the drawing group to a generated target overall width and then to a generated target overall height
    Then the fitted drawing matches the requested overall dimension while preserving its aspect ratio

  @ignore
  Scenario: Translate, center at the origin, and rotate an entire imported sketch layer together as a single object
    Given a pure-2D sketch containing an imported multi-shape vector drawing on its own sketch layer
    When I translate the sketch layer, center it at the origin, and rotate the entire layer together
    Then every shape on the sketch layer moves, centers at the origin, and rotates together as a single object

  @ignore
  Scenario: Apply uniform group scaling, origin centering, and rotation directly during 2D vector drawing import
    Given a DXF or SVG multi-shape vector drawing on disk
    When I import the vector drawing with uniform group scaling, origin centering, and rotation enabled
    Then the imported sketch reflects the requested scale, origin centering, and rotation with intact machinable regions

  @ignore
  Scenario: Reject zero or negative group scale factors cleanly without corrupting existing sketch geometry
    Given a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours
    When I attempt to scale the drawing group by a zero or negative scale factor
    Then the invalid group scale factor is rejected with a clear error and the existing sketch geometry remains unchanged
