@sketches @vectors
Feature: 2D Drawing Group Scaling, Fitting, and Layer Transforms
  As a Signmaker
  I want to scale, fit, move, center, and rotate multi-shape vector drawings as a single group during import or inside an existing sketch without distorting hole-to-outline spacing
  So that complex plaques, logos, and inlay artwork resize cleanly into machinable carving regions

  Scenario: Scale a multi-shape imported vector drawing uniformly around its group center while preserving relative hole-to-outline spacing
    Given a variable "scale" with an arbitrary value between 1.5 and 2.5
    And a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours and inner circles
    When I scale the drawing group uniformly around its group center by factor $scale
    Then all shapes in the drawing scale by factor $scale around the group center with preserved relative hole-to-outline spacing
    And the scaled drawing regenerates at least 2 closed machinable carving regions

  Scenario Outline: Fit a multi-shape imported vector drawing to a target overall dimension while preserving aspect ratio
    Given a variable "target" with an arbitrary value between 60 and 140
    And a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours
    When I apply <fit_mode> to target $target mm on the drawing group
    Then the fitted drawing matches <fit_mode> of $target mm
    And the fitted drawing preserves its original aspect ratio

    Examples:
      | fit_mode   |
      | fit-width  |
      | fit-height |

  Scenario: Translate an imported multi-shape sketch layer by explicit XY offsets as a single object
    Given a variable "dx" with an arbitrary value between 10 and 30
    And a variable "dy" with an arbitrary value between 5 and 20 that is not equal to $dx
    And a pure-2D sketch containing an imported multi-shape vector drawing on its own sketch layer
    When I translate the sketch layer by $dx mm in X and $dy mm in Y
    Then every shape on the sketch layer shifts by $dx mm in X and $dy mm in Y with preserved inter-shape spacing

  Scenario: Center an imported multi-shape sketch layer at the origin as a single object
    Given a pure-2D sketch containing an imported multi-shape vector drawing on its own sketch layer
    When I center the sketch layer at the origin
    Then the centered sketch layer has its bounding center at the origin with preserved inter-shape spacing

  Scenario: Rotate an imported multi-shape sketch layer by an explicit angle as a single object
    Given a variable "angle" with an arbitrary value between 15 and 45
    And a pure-2D sketch containing an imported multi-shape vector drawing on its own sketch layer
    When I rotate the sketch layer by $angle degrees
    Then every shape on the sketch layer rotates together by $angle degrees with preserved inter-shape spacing

  Scenario: Apply uniform group scaling, origin centering, and rotation directly during 2D vector drawing import
    Given a variable "scale" with an arbitrary value between 1.5 and 2.5
    And a variable "angle" with an arbitrary value between 15 and 45
    And a DXF or SVG multi-shape vector drawing on disk
    When I import the vector drawing with scale $scale, origin centering, and rotation $angle degrees
    Then the imported sketch reflects scale $scale, origin centering, and rotation $angle degrees with intact machinable regions

  Scenario Outline: Reject non-positive group scale factors without corrupting existing sketch geometry
    Given a pure-2D sketch containing an imported multi-shape vector drawing with disjoint contours
    When I attempt to scale the drawing group by a <invalid_scale> factor
    Then the group scale request fails with a non-positive-scale error and the existing sketch geometry remains unchanged

    Examples:
      | invalid_scale  |
      | zero-scale     |
      | negative-scale |
