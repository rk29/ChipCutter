@cam @vcarve @sketches
Feature: Two-Stage Flat-Depth V-Carving and V-Inlay Male Plugs
  As a Signmaker
  I want wide flat-bottom V-Carve regions cleared efficiently with a clearing endmill and V-inlay male plugs mirrored and offset inside a bordered pocket
  So that plaques carve quickly with crisp bevels and male plugs mate tightly into female V-carved cavities

  Scenario: Two-stage flat-depth V-Carving clears wide interior areas with a flat endmill before finishing bevels and corners with the V-bit
    Given a pure-2d setup with rectangular-box stock
    And a v-carve operation with a v-bit cutter
    And the operation uses two-stage-flat-clearing
    When I generate toolpaths for the setup
    Then the clearing endmill clears the flat-bottom interior at the configured carve depth inset from the bevel walls
    And the V-bit finishes the perimeter bevels and corners down to the configured carve depth without cutting outside the outline

  Scenario: V-Inlay male plug mode mirrors and offsets artwork inside a bordered pocket to mate with a female V-carved cavity
    Given a pure-2d setup with rectangular-box stock
    And a v-carve operation with a v-bit cutter
    And the operation uses male-inlay-plug
    When I generate toolpaths for the setup
    Then the V-inlay male plug toolpath carves a bordered pocket down to the combined start depth and glue gap around the mirrored plug
    And the uncut raised plug matches the horizontally mirrored outline inset for the V-bit bevel at the start depth
