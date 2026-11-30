@sketches @parametric
Feature: Pure-2D Parametric Sketches and Construction Geometry
  As a CNC Machinist
  I want parametric 2D shapes linked to stock dimensions to evaluate exact closed contours and hole locations, and construction geometry to be excluded from machining
  So that pure-2D parts update automatically when stock dimensions change without cutting helper layouts

  Scenario: Creating parametric 2D shapes linked to stock dimensions on a pure-2D project evaluates exact closed contours and hole locations
    Given a pure-2D project with generated flat stock dimensions
    When I add a parametric 2D sketch with stock-linked shapes and a hole pattern
    Then the sketch evaluates exact closed contours matching the stock-linked formulas
    And the sketch evaluates exact hole locations matching the generated hole pattern

  Scenario: Marking a 2D sketch entity as construction geometry excludes it from machinable regions
    Given a pure-2D project with a 2D sketch containing a machinable shape and a helper shape
    When I mark the helper shape as construction geometry and rebuild sketch regions
    Then the construction geometry is excluded from the sketch's machinable regions
    And the non-construction shape remains available as a machinable region
