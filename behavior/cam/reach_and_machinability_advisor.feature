@cam @reach @advisor
Feature: Tool Reach Inspection and Machinability Advisor Diagnostics
  As a CNC Machinist
  I want tool reach inspection to flag tight concave corners, blocked holes, flute-length limits, and stickout limits, and the Machinability Advisor to diagnose spindle-power stall, cut-depth deflection, and deep helical-bore hazards with one-click fixes
  So that tooling and cutting parameters are verified before machining begins

  Scenario: Tool reach inspection flags tight concave corners and blocked holes for an oversized cutter and clears them for a smaller cutter
    Given a filleted-pocket-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses reach-corner-and-hole-comparison
    When I inspect tool reach for the setup
    Then tool reach inspection reports tight concave corners and a blocked hole
    And tool reach inspection reports zero reach issues

  Scenario: Tool reach inspection flags flute-length and stickout limits on a deep pocket while clearing a relieved-neck cutter
    Given a deep-filleted-pocket-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a short-flute-endmill cutter
    And the operation uses reach-deep-pocket-comparison
    When I inspect tool reach for the setup
    Then tool reach inspection reports a flute-length warning
    And tool reach inspection reports a critical stickout error
    And tool reach inspection reports zero reach issues

  Scenario: The Machinability Advisor flags spindle-power stall on a lower-power machine that passes on a higher-power mill and clears deflection hazards once cut depth is reduced
    Given a pure-2d setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And the operation uses excessive-depth-router-facing
    And a 2d-contour operation with a flat-endmill cutter
    And the operation uses heavy-slotting-power-comparison
    When I run the Machinability Advisor on the setup
    And I reduce the facing cut depth
    And I run the Machinability Advisor on the setup
    And I select the lower-power machine profile for the setup
    And I run the Machinability Advisor on the setup
    And I select the higher-power mill profile for the setup
    And I run the Machinability Advisor on the setup
    Then the Machinability Advisor reports a critical cutting hazard
    And the Machinability Advisor reports zero critical hazards
    And the lower-power machine flags a critical spindle-power stall
    And the higher-power mill reports no spindle-power stall

  Scenario: The Machinability Advisor flags inner-arc overload, full-depth finish, and chip-evacuation hazards on deep helical bores, and applying its recommended fixes clears all hazards
    Given a pure-2d setup with deep-rectangular-box stock
    And a helical-bore operation with a flat-endmill cutter
    And the operation uses uncompensated-deep-helical-bore
    When I run the Machinability Advisor on the setup
    And I apply the recommended Machinability Advisor fixes
    Then the Machinability Advisor reports a critical cutting hazard
    And the Machinability Advisor reports zero critical hazards
