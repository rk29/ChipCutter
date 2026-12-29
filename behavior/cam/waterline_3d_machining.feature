@cam @3d
Feature: 3D Waterline Z-Level Machining Strategies, Stepdowns, Slope Filtering, Ordering, and Ramping
  As a CNC Machinist
  I want 3D Waterline machining to honor adaptive cusp-limited stepdowns, uniform even versus uneven stepdowns, flat-plateau detection, slope-angle filtering, by-level versus by-depth-region ordering, climb versus conventional cut direction, machining boundaries, stock allowances, and contour-following ramp descents
  So that steep walls and multi-boss 3D cavities finish smoothly, predictably, and without crashes or gouges

  Scenario: 3D Waterline machining with adaptive cusp-limited stepdowns and flat-plateau detection refines shallow slopes and lands on horizontal flats
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses uniform-stepdown-no-flats-waterline
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses adaptive-cusp-and-detect-flats-waterline
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the adaptive flat-detecting 3D Waterline operation subdivides shallow slope levels within target cusp height and hits horizontal flat plateaus
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Non-adaptive even-stepdown 3D Waterline spaces all Z levels equally
    Given a circular-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses uniform-even-stepdown-waterline
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the even-stepdown 3D Waterline operation spaces all Z levels equally
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Non-adaptive uneven-stepdown 3D Waterline steps by maximum stepdown with a shorter final remainder level
    Given a circular-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses uniform-uneven-stepdown-waterline
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the uneven-stepdown 3D Waterline operation steps by maximum stepdown with a shorter final remainder level
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: 3D Waterline slope-angle filtering restricts contours to steep walls
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses steep-walls-only-waterline
    When I generate toolpaths for the setup
    Then the steep-walls-only 3D Waterline operation restricts cutting passes to steep wall zones

  Scenario: 3D Waterline fails when the configured slope band excludes all geometry
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses excluded-slope-band-waterline
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with a slope-band-excludes-all-geometry CAM error

  Scenario: By-level climb 3D Waterline finishes each Z level across bosses in climb direction
    Given a dual-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses by-level-climb-waterline
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the by-level climb 3D Waterline operation finishes each Z level across bosses in climb direction
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: By-depth-region conventional 3D Waterline finishes each boss stack in conventional direction
    Given a dual-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And the operation uses by-depth-region-conventional-waterline
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the by-depth-region conventional 3D Waterline operation finishes each boss stack in conventional direction
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: 3D Waterline machining honors machining boundaries, radial and axial stock-to-leave, and contour-following ramp descents
    Given a circular-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-waterline operation with a ball-nose cutter
    And a model-silhouette boundary with tool-inside
    And the operation uses waterline-ramped-with-stock-allowance
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the ramped 3D Waterline operation stays inside the model silhouette
    And the ramped 3D Waterline operation preserves radial and axial stock-to-leave
    And the ramped 3D Waterline operation descends smoothly along contour-following ramps
    And setup stock simulation reports zero critical-crashes-or-gouges
