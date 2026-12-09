@cam @3d
Feature: 3D Waterline Z-Level Machining Strategies, Stepdowns, Slope Filtering, Ordering, and Ramping
  As a CNC Machinist
  I want 3D Waterline machining to honor adaptive cusp-limited stepdowns, uniform even versus uneven stepdowns, flat-plateau detection, slope-angle filtering, by-level versus by-depth-region ordering, climb versus conventional cut direction, machining boundaries, stock allowances, and contour-following ramp descents
  So that steep walls and multi-boss 3D cavities finish smoothly, predictably, and without crashes or gouges

  @ignore
  Scenario: 3D Waterline machining with adaptive cusp-limited stepdowns and flat-plateau detection refines shallow slopes and lands on horizontal flats
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses uniform-stepdown-no-flats-waterline
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses adaptive-cusp-and-detect-flats-waterline
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the adaptive flat-detecting 3D Waterline operation subdivides shallow slope levels within target cusp height and hits horizontal flat plateaus
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Non-adaptive 3D Waterline machining honors even stepdowns versus fixed maximum stepdown with a final remainder level
    Given a circular-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses uniform-even-stepdown-waterline
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses uniform-uneven-stepdown-waterline
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the even-stepdown 3D Waterline operation spaces all Z levels equally while the uneven-stepdown operation steps by maximum stepdown with a shorter final remainder level
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: 3D Waterline slope-angle filtering restricts contours to steep walls and reports an actionable error when the slope band excludes all geometry
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses steep-walls-only-waterline
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses excluded-slope-band-waterline
    When I attempt to generate toolpaths for the setup
    Then the steep-walls-only 3D Waterline operation restricts cutting passes to steep wall zones
    And toolpath generation fails with an actionable error

  @ignore
  Scenario: 3D Waterline machining honors by-level versus by-depth-region ordering and climb versus conventional cut orientation across multiple bosses
    Given a dual-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses by-level-climb-waterline
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses by-depth-region-conventional-waterline
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the by-level climb 3D Waterline operation finishes each Z level across bosses in climb direction while the by-depth-region conventional operation finishes each boss stack in conventional direction
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: 3D Waterline machining honors machining boundaries, radial and axial stock-to-leave, and contour-following ramp descents
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And a model-silhouette boundary with tool-inside
    And the operation uses waterline-ramped-with-stock-allowance
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the ramped 3D Waterline operation stays inside the model silhouette, preserves radial and axial stock-to-leave, and descends smoothly along contour-following ramps
    And setup stock simulation reports zero critical-crashes-or-gouges
