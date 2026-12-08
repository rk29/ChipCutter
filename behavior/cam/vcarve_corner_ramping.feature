@cam @vcarve @sketches
Feature: V-Carve Acute Corner Depth Ramping
  As a Signmaker
  I want V-Carve operations to ramp upward smoothly into acute interior corners
  So that carved lettering and shapes form crisp interior points without cutting outside the artwork outline

  Scenario: V-Carving ramps upward into acute interior corners according to the V-bit angle
    Given a pure-2d setup with deep-rectangular-box stock
    And a v-carve operation with a v-bit cutter
    And the operation uses acute-corner-contour
    When I generate toolpaths for the setup
    Then the toolpath ramps upward into each acute corner matching the generated V-bit angle
    And the carved groove stays inside the closed vector boundary
