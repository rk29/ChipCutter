@sketches @typography @vectors
Feature: Single-Line Engraving Fonts, 2D Sketch Snapping and Picking, and Invalid Vector Rejection
  As a Signmaker
  I want built-in single-line engraving fonts to render lowercase, digit, punctuation, and mirrored multi-line text cleanly, 2D sketch snapping and entity picking to lock onto exact targets, and empty DXF or malformed SVG files to be rejected with clear errors
  So that lettering layouts and 2D artwork can be drafted, edited, and engraved accurately

  @ignore
  Scenario: Placing lowercase, digit, and punctuation text in each built-in single-line engraving font produces open single-pass strokes
    Given a pure-2D sketch prepared for lettering
    When I place lowercase, digit, and punctuation text using the simplex-sans single-line font
    And I place lowercase, digit, and punctuation text using the duplex-roman single-line font
    And I place lowercase, digit, and punctuation text using the monospace single-line font
    And I place lowercase, digit, and punctuation text using the script single-line font
    Then every built-in single-line engraving font produces open single-pass strokes covering lowercase letters, digits, and punctuation at the generated height

  @ignore
  Scenario: Placing mirrored multi-line single-line engraving text lays out stacked lines horizontally reversed for reverse signage
    Given a pure-2D sketch prepared for lettering
    When I place mirrored multi-line single-line engraving text at a generated height
    Then the engraved strokes are arranged across multiple lines and horizontally mirrored within the expected bounding width

  @ignore
  Scenario: Snapping a 2D sketch point locks accurately onto grid, origin, endpoint, midpoint, center, and circle quadrant targets
    Given a pure-2D sketch containing lines and a circle at generated coordinates
    When I snap a sketch point near the grid target
    And I snap a sketch point near the origin target
    And I snap a sketch point near the endpoint target
    And I snap a sketch point near the midpoint target
    And I snap a sketch point near the center target
    And I snap a sketch point near the quadrant target
    Then each sketch snap resolves to the exact geometric target coordinates within tolerance

  @ignore
  Scenario: Picking 2D sketch entities selects the targeted line, arc, circle, rectangle, and text entity accurately
    Given a pure-2D sketch containing a line, an arc, a circle, a rectangle, and text at generated coordinates
    When I pick the line entity in the 2D sketch
    And I pick the arc entity in the 2D sketch
    And I pick the circle entity in the 2D sketch
    And I pick the rectangle entity in the 2D sketch
    And I pick the text entity in the 2D sketch
    Then each 2D sketch pick identifies the exact targeted sketch entity

  @ignore
  Scenario: Rejecting an empty DXF drawing and a malformed SVG vector file reports clear parse errors
    Given empty-dxf-file on disk
    And malformed-svg-xml on disk
    When I attempt to import each invalid vector file
    Then attempting to import rejects the empty-dxf-file with a clear error
    And attempting to import rejects the malformed-svg-xml with a clear error
