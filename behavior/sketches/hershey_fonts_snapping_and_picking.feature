@sketches @typography @vectors
Feature: Single-Line Engraving Fonts, 2D Sketch Snapping and Picking, and Invalid Vector Rejection
  As a Signmaker
  I want built-in single-line engraving fonts to render lowercase, digit, punctuation, and mirrored multi-line text cleanly, 2D sketch snapping and entity picking to lock onto exact targets, and empty DXF or malformed SVG files to be rejected with clear errors
  So that lettering layouts and 2D artwork can be drafted, edited, and engraved accurately

  Scenario Outline: Placing lowercase, digit, and punctuation text in a built-in single-line engraving font produces open single-pass strokes
    Given a variable "height" with an arbitrary value between 6 and 12
    And a pure-2D sketch prepared for lettering
    When I place lowercase, digit, and punctuation text at height $height mm using the <font> single-line font
    Then the <font> single-line engraving font produces open single-pass strokes covering lowercase letters, digits, and punctuation at height $height mm

    Examples:
      | font         |
      | simplex-sans |
      | duplex-roman |
      | monospace    |
      | script       |

  Scenario: Placing mirrored multi-line single-line engraving text lays out stacked lines horizontally reversed for reverse signage
    Given a variable "height" with an arbitrary value between 8 and 14
    And a pure-2D sketch prepared for lettering
    When I place mirrored multi-line single-line engraving text at height $height mm
    Then the engraved strokes span two stacked lines for height $height mm with horizontally mirrored X extents

  Scenario Outline: Snapping a 2D sketch point locks onto the targeted geometric snap anchor
    Given a pure-2D sketch containing lines and a circle at generated coordinates
    When I snap a sketch point near the <target> target
    Then the <target> sketch snap resolves to the exact geometric target coordinates within tolerance

    Examples:
      | target   |
      | grid     |
      | origin   |
      | endpoint |
      | midpoint |
      | center   |
      | quadrant |

  Scenario Outline: Picking a 2D sketch entity selects the targeted geometric entity
    Given a pure-2D sketch containing a line, an arc, a circle, a rectangle, and text at generated coordinates
    When I pick the <entity> entity in the 2D sketch
    Then the 2D sketch pick identifies the exact targeted <entity> entity

    Examples:
      | entity    |
      | line      |
      | arc       |
      | circle    |
      | rectangle |
      | text      |

  Scenario Outline: Rejecting an empty DXF drawing or malformed SVG vector file reports a format-specific parse error
    Given <fixture> on disk
    When I attempt to import the invalid vector file
    Then attempting to import the invalid vector file fails with a <error_kind> error

    Examples:
      | fixture           | error_kind      |
      | empty-dxf-file    | dxf-parse-error |
      | malformed-svg-xml | svg-parse-error |
