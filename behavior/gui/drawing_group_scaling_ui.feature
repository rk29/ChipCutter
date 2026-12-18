@gui @sketches
Feature: Interactive 2D Vector Import Group Scaling and Sketch Inspector Group Transform Controls
  As a Signmaker
  I want to scale and center multi-shape vector drawings in the 2D import dialog with live preview dimensions, transform entire imported sketch layers in the Sketch Inspector with undo support, and keep all transform controls layout-stable
  So that resizing and positioning artwork before carving is visual, reversible, and readable

  @ignore
  Scenario: Scale and center a multi-shape vector drawing inside the 2D import dialog and verify the preview dimensions update before committing
    Given an open desktop workspace
    And a DXF or SVG multi-shape vector drawing ready to import
    When I open the 2D vector import dialog and adjust uniform group scale and origin centering
    Then the 2D vector import dialog updates the preview dimensions accurately before committing the sketch

  @ignore
  Scenario: Scale, move, and rotate an imported multi-shape sketch layer from the Sketch Inspector group transform controls and revert cleanly with undo
    Given an open desktop workspace
    And the workspace contains a pure-2D sketch with an imported multi-shape vector drawing
    When I scale, move, and rotate the imported sketch layer using the Sketch Inspector group transform controls
    And I invoke undo
    Then the Sketch Inspector group transform controls update the entire imported sketch layer and revert cleanly with undo

  @ignore
  Scenario: Keep the 2D import dialog and Sketch Inspector group transform controls layout-stable without missing glyphs
    Given an open desktop workspace
    And the workspace contains a pure-2D sketch with an imported multi-shape vector drawing
    When I inspect the 2D vector import dialog and the Sketch Inspector group transform controls
    Then both the 2D vector import dialog and Sketch Inspector group transform controls maintain stable layout with zero missing glyphs
