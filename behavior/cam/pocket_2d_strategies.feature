@cam @pocket
Feature: 2D Pocket and 2D Adaptive Clearing Strategies, Entry Modes, and Validation
  As a CNC Machinist
  I want 2D Pocket and 2D Adaptive operations to break cleanly out of open 3D channels, honor zig-zag raster angles, wall-finish leads and stock allowances, cavity entry strategies, depth stepdown and retract policies, analytical previous-tool rest machining, adaptive cut direction and chip-thinning options, and invalid-input errors
  So that every 2D pocketing and adaptive clearing setup cuts cleanly, efficiently, and safely without leftover rim walls or silent parameter failures

  @ignore
  Scenario: Open 2D pocket on a U-channel 3D model clears open stock margins from free air across all clearing strategies without leaving rim walls
    Given a u-channel-bracket 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses open-channel-contour-parallel
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses open-channel-zig-zag
    And a 2d-adaptive operation with a flat-endmill cutter
    And the operation uses open-channel-adaptive
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then every open-channel pocket strategy enters from free air outside raw stock and breaks past both open stock ends
    And simulated stock clears the open U-channel floor cleanly with zero leftover rim walls
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Zig-zag 2D pocket honors configured raster pass angles and cleans the pocket perimeter
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses zig-zag-axis-aligned-pocket
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses zig-zag-angled-pocket
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then each zig-zag pocket orients its parallel roughing passes along its configured pass angle and cleans the perimeter
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: 2D pocket wall finishing emits tangent lead-in, lead-out, and seam overlap while honoring radial and axial stock-to-leave
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses pocket-with-wall-finish-leads-and-allowance
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses pocket-without-wall-finish
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the wall-finished pocket emits a dedicated finishing pass with tangent lead-in, lead-out, and seam overlap while honoring radial and axial stock-to-leave
    And the rough-only pocket omits the wall finishing pass and stays inside the pocket walls
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Enclosed 2D pockets honor linear ramp, direct plunge, pre-drilled pilot entry, and narrow-slot helical ramp fallback with warning
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with linear-ramp cavity entry
    And a 2d-pocket operation with direct-plunge cavity entry
    And a 2d-pocket operation with pre-drilled cavity entry
    And a 2d-pocket operation with narrow-slot-helical-fallback cavity entry
    When I generate toolpaths for the setup
    Then each cavity entry mode generates its corresponding linear ramp, direct plunge, pre-drilled pilot plunge, or narrow-slot linear ramp fallback
    And toolpath generation emits a diagnostic warning

  @ignore
  Scenario: Multi-depth 2D pockets honor even stepdowns and minimum-retract versus full-clearance linking policies
    Given a pure-2d setup with deep-rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses even-stepdown-minimum-retract-pocket
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses uneven-stepdown-full-clearance-pocket
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the even-stepdown minimum-retract pocket divides cut depth into equal levels and links at retract height
    And the uneven-stepdown full-clearance pocket steps by maximum stepdown with a final remainder level and retracts to full clearance between regions
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Analytical previous-tool 2D rest pocketing clears tight corners unreachable by a larger reference cutter without an upstream operation
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses analytical-previous-tool-rest-pocket
    When I generate toolpaths for the setup
    Then the analytical previous-tool 2D rest pocket machines only tight corners unreachable by the larger reference cutter without an upstream operation

  @ignore
  Scenario: 2D Adaptive clearing honors cut direction, radial chip-thinning feed boost, and stay-down micro-lift clearance
    Given a pure-2d setup with rectangular-box stock
    And a 2d-adaptive operation with a flat-endmill cutter
    And the operation uses adaptive-climb-with-chip-thinning
    And a 2d-adaptive operation with a flat-endmill cutter
    And the operation uses adaptive-conventional-without-chip-thinning
    And a 2d-adaptive operation with a flat-endmill cutter
    And the operation uses adaptive-both-ways-with-micro-lift
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then each 2D Adaptive operation honors its configured cut direction, radial chip-thinning feed boost, and stay-down micro-lift clearance
    And setup stock simulation reports zero critical-crashes-or-gouges

  @ignore
  Scenario: Attempting to generate a 2D pocket with an empty selection or an oversized stepover fails with actionable errors
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses empty-selection-pocket
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses oversized-stepover-pocket
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an actionable error
