@cam @reach @advisor
Feature: Tool Reach Inspection and Machinability Advisor Diagnostics
  As a CNC Machinist
  I want tool reach inspection to flag tight concave corners, blocked holes, flute-length limits, and stickout limits, and the Machinability Advisor to diagnose spindle-power stall, cut-depth deflection, and deep helical-bore hazards with one-click fixes
  So that tooling and cutting parameters are verified before machining begins

  Scenario Outline: 3D pocket tool reach inspection evaluates tight concave fillets for <cutter>
    Given a filleted-pocket-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a <cutter> cutter
    And tool reach inspection targets the 3D filleted pocket cutter
    When I inspect tool reach for the setup
    Then tool reach inspection reports <finding>

    Examples:
      | cutter               | finding              |
      | larger-flat-endmill  | tight-corner-warning |
      | smaller-flat-endmill | zero-reach-issues    |

  Scenario Outline: 2D sketch tool reach inspection evaluates rounded corners and small holes for <cutter>
    Given a pure-2d setup with rectangular-box stock
    And a 2d-pocket operation with a <cutter> cutter
    And tool reach inspection targets a 2D rounded pocket and small hole sketch
    When I inspect tool reach for the setup
    Then tool reach inspection reports <finding>

    Examples:
      | cutter               | finding                        |
      | larger-flat-endmill  | tight-corners-and-blocked-hole |
      | smaller-flat-endmill | zero-reach-issues              |

  Scenario Outline: Deep pocket tool reach inspection evaluates <reach_cutter> limits
    Given a deep-filleted-pocket-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a short-flute-endmill cutter
    And the deep pocket reach check uses a <reach_cutter> cutter
    When I inspect tool reach for the setup
    Then tool reach inspection reports <finding>

    Examples:
      | reach_cutter   | finding                 |
      | short-flute    | flute-length-warning    |
      | short-stickout | critical-stickout-error |
      | relieved-neck  | zero-reach-issues       |

  Scenario: The Machinability Advisor flags a critical deflection hazard on excessive-depth router facing
    Given a pure-2d setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And the facing operation uses excessive router cut depth
    When I run the Machinability Advisor on the setup
    Then the Machinability Advisor reports critical-cutting-hazard

  Scenario: Reducing excessive router facing cut depth clears Machinability Advisor hazards
    Given a pure-2d setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And the facing operation uses excessive router cut depth
    When I reduce the facing cut depth
    And I run the Machinability Advisor on the setup
    Then the Machinability Advisor reports zero-critical-hazards

  Scenario Outline: The Machinability Advisor evaluates heavy slotting spindle power on a <tier>
    Given a pure-2d setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter
    And the contour operation uses heavy slotting on a <tier>
    When I run the Machinability Advisor on the setup
    Then the <tier> <outcome>

    Examples:
      | tier                | outcome                      |
      | lower-power-machine | flags-critical-spindle-stall |
      | higher-power-mill   | reports-no-spindle-stall     |

  Scenario: The Machinability Advisor flags inner-arc overload, full-depth finish, and chip-evacuation hazards on deep helical bores
    Given a pure-2d setup with deep-rectangular-box stock
    And a helical-bore operation with a flat-endmill cutter
    And the helical bore uses uncompensated deep-bore parameters
    When I run the Machinability Advisor on the setup
    Then the Machinability Advisor flags helical inner-arc overload, full-depth finish, and deep-hole chip evacuation hazards

  Scenario: Applying Machinability Advisor fixes clears all deep helical bore hazards
    Given a pure-2d setup with deep-rectangular-box stock
    And a helical-bore operation with a flat-endmill cutter
    And the helical bore uses uncompensated deep-bore parameters
    When I apply the recommended Machinability Advisor fixes
    Then the Machinability Advisor reports zero-critical-hazards
