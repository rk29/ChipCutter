@sketches @vectors
Feature: DXF and SVG 2D Vector Artwork Import
  As a Signmaker
  I want to import DXF drawings and SVG artwork with accurate units, DPI scaling, layer filtering, gap healing, and island classification while rejecting malformed files
  So that imported vector layouts produce clean closed shapes ready for carving

  Scenario: Importing a DXF drawing applies unit overrides, skips non-printing layers, heals small endpoint gaps, and classifies outer shapes with inner islands
    Given a DXF drawing with generated inch dimensions, a non-printing layer, a small endpoint gap, and an inner island
    When I import the DXF drawing with an inch unit override
    Then the imported sketch dimensions match the generated inch dimensions converted to millimeters
    And non-printing layer geometry is omitted from the imported sketch
    And the small endpoint gap is healed into a closed outer shape containing the inner island

  Scenario: Importing an SVG artwork applies the configured DPI scale and flips coordinates into machining orientation
    Given a unitless SVG artwork with generated pixel dimensions and an upper-quadrant shape
    When I import the SVG artwork with a configured DPI scale
    Then the imported sketch canvas and shape dimensions match the generated pixel dimensions scaled by the configured DPI
    And the upper-quadrant shape is flipped into machining orientation

  Scenario: Importing a malformed DXF or SVG file fails with a clear parse error
    Given a malformed DXF or SVG vector file
    When I attempt to import the malformed vector file
    Then the vector import fails with a clear parse error
