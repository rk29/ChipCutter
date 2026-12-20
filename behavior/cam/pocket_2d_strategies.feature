@cam @pocket
Feature: 2D Pocket and 2D Adaptive Clearing Strategies, Entry Modes, and Validation
  As a CNC Machinist
  I want 2D Pocket and 2D Adaptive operations to break cleanly out of open 3D channels, honor zig-zag raster angles, wall-finish leads and stock allowances, cavity entry strategies, depth stepdown and retract policies, analytical previous-tool rest machining, adaptive cut direction and chip-thinning options, and invalid-input errors
  So that every 2D pocketing and adaptive clearing setup cuts cleanly, efficiently, and safely without leftover rim walls or silent parameter failures

  Scenario Outline: Open <operation> with <strategy> clears U-channel open stock margins from free air without leaving rim walls
    Given a u-channel-bracket 3D model
    And a 3-axis setup with rectangular-box stock
    And a <operation> operation with a flat-endmill cutter
    And the operation uses <strategy>
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the open-channel pocket enters from free air outside raw stock and breaks past both open stock ends
    And simulated stock clears the open U-channel floor with zero leftover rim walls
    And setup stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | operation   | strategy                      |
      | 2d-pocket   | open-channel-contour-parallel |
      | 2d-pocket   | open-channel-zig-zag          |
      | 2d-adaptive | open-channel-adaptive         |

  Scenario Outline: Zig-zag 2D pocket with <modifier> honors its configured raster pass angle and cleans the perimeter
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses <modifier>
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the zig-zag pocket orients its parallel roughing passes along its configured pass angle and cleans the perimeter
    And setup stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | modifier                    |
      | zig-zag-axis-aligned-pocket |
      | zig-zag-angled-pocket       |

  Scenario: 2D pocket wall finishing emits tangent lead-in, lead-out, and seam overlap while honoring radial and axial stock-to-leave
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses pocket-with-wall-finish-leads-and-allowance
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the wall-finished pocket emits a dedicated finishing pass with tangent lead-in, lead-out, and seam overlap
    And the wall-finished pocket honors radial and axial stock-to-leave
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Rough-only 2D pocket without wall finishing omits the finishing pass and stays inside the pocket walls
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses pocket-without-wall-finish
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the rough-only pocket omits the wall finishing pass and stays inside the pocket walls
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario Outline: Enclosed 2D pocket honors <entry_mode> cavity entry
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with <entry_mode> cavity entry
    When I generate toolpaths for the setup
    Then the enclosed 2D pocket generates its <entry_mode> entry strategy

    Examples:
      | entry_mode    |
      | linear-ramp   |
      | direct-plunge |
      | pre-drilled   |

  Scenario: Narrow-slot helical entry falls back to a linear ramp with a warning
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with narrow-slot-helical-fallback cavity entry
    When I generate toolpaths for the setup
    Then the enclosed 2D pocket generates its narrow-slot-helical-fallback entry strategy
    And toolpath generation emits a narrow-slot-helical-fallback CAM warning

  Scenario: Even-stepdown minimum-retract 2D pocket divides cut depth equally and links at retract height
    Given a pure-2d setup with deep-rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses even-stepdown-minimum-retract-pocket
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the even-stepdown minimum-retract pocket divides cut depth into equal levels and links at retract height
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Uneven-stepdown full-clearance 2D pocket steps by maximum stepdown with a remainder level and retracts to full clearance
    Given a pure-2d setup with deep-rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses uneven-stepdown-full-clearance-pocket
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the uneven-stepdown full-clearance pocket steps by maximum stepdown with a final remainder level and retracts to full clearance between regions
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Analytical previous-tool 2D rest pocketing clears tight corners unreachable by a larger reference cutter without an upstream operation
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses analytical-previous-tool-rest-pocket
    When I generate toolpaths for the setup
    Then the analytical previous-tool 2D rest pocket machines only tight corners unreachable by the larger reference cutter without an upstream operation

  Scenario Outline: 2D Adaptive clearing honors <option>
    Given a pure-2d setup with rectangular-box stock
    And a 2d-adaptive operation with a flat-endmill cutter
    And the operation uses <option>
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the 2D Adaptive operation honors its <option> configuration
    And setup stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | option                                    |
      | adaptive-climb-with-chip-thinning         |
      | adaptive-conventional-without-chip-thinning |
      | adaptive-both-ways-with-micro-lift        |

  Scenario Outline: Attempting to generate a 2D pocket with <modifier> fails with a <error_kind> error
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses <modifier>
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with a <error_kind> CAM error

    Examples:
      | modifier                  | error_kind                |
      | empty-selection-pocket    | empty-pocket-selection    |
      | oversized-stepover-pocket | oversized-pocket-stepover |
