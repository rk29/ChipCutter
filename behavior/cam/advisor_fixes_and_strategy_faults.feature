@cam @advisor
Feature: Machinability Advisor Auto-Fixes, Strategy Validation Faults, and Extended CAM Modes
  As a CNC Machinist
  I want Machinability Advisor one-click fixes to repair cutting hazards across strategies, undercut and rotary strategy validation to reject every single-fault defect, and extended 2.5D/3D/rotary/stock modes to generate verified toolpaths
  So that every unsafe parameter is caught early and every strategy mode cuts without crashes or target gouges

  Scenario Outline: Applying Machinability Advisor auto-fix <fix> updates the operation parameter and clears the advisory
    Given a pure-2d setup with deep-rectangular-box stock
    And a machinability advisor test case configured for <fix>
    When I apply the <fix> Machinability Advisor fix to the operation
    Then the <fix> Machinability Advisor fix updates the operation parameter
    And the targeted <fix> advisory is resolved

    Examples:
      | fix                           |
      | set-stepover                  |
      | set-cutting-feed              |
      | set-ramp-feed                 |
      | set-plunge-feed               |
      | disable-deep-bore-finish-pass |
      | enable-bore-peck-retract      |

  Scenario Outline: Applying a stepover Machinability Advisor fix updates the strategy radial engagement on <strategy>
    Given a pure-2d setup with deep-rectangular-box stock
    And a <strategy> operation prepared for a stepover advisor fix
    When I apply a reduced stepover Machinability Advisor fix to the <strategy> operation
    Then the <strategy> operation records the reduced stepover parameter
    And the <strategy> operation is marked dirty for regeneration

    Examples:
      | strategy        |
      | facing          |
      | contour-2d      |
      | adaptive-2d     |
      | adaptive-3d     |
      | parallel-3d     |
      | scallop-3d      |
      | slot-undercut   |
      | rotary-2-linear |

  Scenario: Pure twist-drill machinability analysis evaluates axial drilling physics without radial bend hazards
    Given a pure-2d setup with deep-rectangular-box stock
    And a pure twist-drill drilling operation configured for machinability analysis
    When I run the Machinability Advisor on the drill setup
    Then the drill machinability report records axial cutting power and zero radial deflection hazards

  Scenario: Single-flute versus four-flute cantilever physics reflects lower bending stiffness and safety factor for single-flute cutters
    Given a pure-2d setup with deep-rectangular-box stock
    And a cantilevered endmill cutting case prepared for flute-count physics comparison
    When I compare single-flute and four-flute cutting physics on the operation
    Then the single-flute cutter reports higher tip deflection than the four-flute cutter
    And the single-flute cutter reports a lower bending safety factor than the four-flute cutter

  Scenario Outline: Undercut and 3D deburr strategy validation flags single-fault <fault>
    Given a single-fault undercut or deburr operation configured with <fault>
    When I validate the single-fault strategy project
    Then single-fault strategy validation flags <fault>

    Examples:
      | fault                        |
      | deburr-zero-width            |
      | deburr-underside-non-lollipop|
      | deburr-chamfer-span-exceeded |
      | slot-oversized-diameter      |
      | slot-neck-collides-throat    |
      | slot-flat-endmill-tslot      |
      | dovetail-angle-mismatch      |
      | dovetail-shallow-cut-height  |

  Scenario Outline: Strategy depth, undercut, and rotary validation flags single-fault <fault>
    Given a single-fault depth or rotary strategy operation configured with <fault>
    When I validate the single-fault depth or rotary strategy project
    Then single-fault depth or rotary strategy validation flags <fault>

    Examples:
      | fault                               |
      | dovetail-neck-exceeds-throat        |
      | dovetail-upper-flank-exceeds-throat |
      | undercut-3d-zero-stepdown           |
      | undercut-3d-invalid-overhang-angle  |
      | rotary-sim-without-simultaneous-mode|
      | rotary-invalid-angular-span         |
      | slot-neck-shorter-than-depth        |
      | dovetail-neck-shorter-than-depth    |

  Scenario Outline: Extended 2.5D and 3D strategy mode <mode> generates verified toolpaths
    Given an extended CAM strategy setup configured for <mode>
    When I generate toolpaths for the extended strategy setup
    Then the extended strategy toolpath for <mode> satisfies its geometric pass contract
    And stock verification for the extended strategy <mode> reports zero rapid crashes

    Examples:
      | mode                         |
      | facing-zigzag-with-island    |
      | open-contour-leads-wear-comp |
      | pocket-center-bore-entry     |
      | pocket-plunge-zigzag         |
      | multi-hole-2opt-drill        |
      | external-right-hand-thread   |
      | parallel-3d-conventional     |
      | waterline-3d-slope-filter    |

  Scenario Outline: Feed optimization, rotary direction, stock conversion, and fixture plate <mode> behaves as specified
    Given a CAM engineering setup configured for <mode>
    When I execute the CAM engineering evaluation for <mode>
    Then the CAM engineering outcome for <mode> satisfies its behavioral contract

    Examples:
      | mode                          |
      | corner-arc-feed-optimization  |
      | rotary-left-hand-cw           |
      | stock-relative-to-fixed-box   |
      | stock-fixed-box-to-cylinder   |
      | fixture-plate-combined-grid   |
      | fixture-plate-out-of-bounds   |
