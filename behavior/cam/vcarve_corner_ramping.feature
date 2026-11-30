@cam @vcarve @sketches
Feature: V-Carve Acute Corner Depth Ramping
  As a Signmaker
  I want V-Carve operations to ramp upward smoothly into acute interior corners
  So that carved lettering and shapes form crisp interior points without cutting outside the artwork outline

  Scenario: V-Carving ramps upward into acute interior corners according to the V-bit angle
    Given a setup on flat stock thicker than the maximum carve depth with a closed vector contour containing acute interior corners
    And a V-Carve operation using a V-bit cutter
    When I generate toolpaths for the setup
    Then the toolpath ramps upward into each acute corner matching the generated V-bit angle
    And the carved groove stays inside the closed vector boundary
