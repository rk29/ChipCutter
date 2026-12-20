@gui @sketches
Feature: Interactive 2D Vector Import Group Scaling and Sketch Inspector Group Transform Controls
  As a Signmaker
  I want to scale and center multi-shape vector drawings in the 2D import dialog with live preview dimensions, transform entire imported sketch layers in the Sketch Inspector with undo support, and keep all transform controls layout-stable
  So that resizing and positioning artwork before carving is visual, reversible, and readable

  Scenario: Scale and center a multi-shape vector drawing inside the 2D import dialog and verify preview dimensions before committing
    Given an open desktop workspace
    And a DXF or SVG multi-shape vector drawing ready to import
    And a variable "scale" with an arbitrary value between 1.5 and 2.5
    When I open the 2D vector import dialog and apply uniform scale $scale with origin centering
    Then the 2D vector import dialog scales preview dimensions by $scale and centers bounds at origin before committing

  Scenario: Centering an imported multi-shape sketch layer at origin from the Sketch Inspector centers its bounds
    Given an open desktop workspace
    And the workspace contains a pure-2D sketch with an imported multi-shape vector drawing
    When I click Center at Origin in the Sketch Inspector group transform controls
    Then the imported sketch layer bounding box is centered at origin

  Scenario: Scale, move, and rotate an imported multi-shape sketch layer from the Sketch Inspector group transform controls
    Given an open desktop workspace
    And the workspace contains a pure-2D sketch with an imported multi-shape vector drawing
    When I scale, move, and rotate the imported sketch layer using the Sketch Inspector group transform controls
    Then the Sketch Inspector group transform updates the sketch layer bounding box
    And dependent operations are marked out of date

  Scenario: Undoing a Sketch Inspector group transform restores the pre-transform sketch layer bounding box
    Given an open desktop workspace
    And the workspace contains a pure-2D sketch with an imported multi-shape vector drawing
    And the imported sketch layer has been scaled, moved, and rotated in the Sketch Inspector
    When I invoke undo
    Then undo restores the pre-transform sketch layer bounding box

  Scenario: 2D vector import dialog maintains layout drift within 1 px and zero exotic glyphs
    Given an open desktop workspace
    And the workspace contains a pure-2D sketch with an imported multi-shape vector drawing
    When I inspect the 2D vector import dialog for layout stability
    Then the 2D vector import dialog maintains layout drift within 1 px and zero missing glyphs

  Scenario: Sketch Inspector group transform controls maintain layout stability with zero exotic glyphs
    Given an open desktop workspace
    And the workspace contains a pure-2D sketch with an imported multi-shape vector drawing
    When I inspect the Sketch Inspector group transform controls for layout stability
    Then the Sketch Inspector group transform controls render Layer Bounds with zero missing glyphs
