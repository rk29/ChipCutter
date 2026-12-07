@cam @reach @advisor
Feature: Tool Reach Inspection and Machinability Advisor Diagnostics
  As a CNC Machinist
  I want tool reach inspection to flag tight concave corners, blocked holes, flute-length limits, and stickout limits, and the Machinability Advisor to diagnose spindle-power stall, cut-depth deflection, and deep helical-bore hazards with one-click fixes
  So that tooling and cutting parameters are verified before machining begins

  Scenario: Tool reach inspection flags tight concave corners and blocked holes for an oversized cutter and clears them for a smaller cutter
    Given a 3D pocket with a tight concave corner fillet and a 2D sketch with rounded corners and a small hole
    When I inspect tool reach for the setup
    Then tool reach inspection flags tight concave corners and the blocked hole for the oversized cutter
    And tool reach inspection reports zero reach issues

  Scenario: Tool reach inspection flags flute-length and stickout limits on a deep pocket while clearing a relieved-neck cutter
    Given a deep 3D pocket exceeding a standard cutter's flute length and stickout
    When I inspect tool reach for the setup
    Then tool reach inspection flags a flute-length warning for the short-flute cutter
    And tool reach inspection flags a critical stickout error for the short-stickout cutter
    And tool reach inspection reports zero reach issues

  Scenario: The Machinability Advisor flags spindle-power stall on a lower-power machine that passes on a higher-power mill and clears deflection hazards once cut depth is reduced
    Given a facing operation with excessive cut depth on a desktop router and a heavy slotting operation evaluated on both a lower-power machine and a higher-power mill
    When I run the Machinability Advisor on the setup
    And I reduce the facing cut depth
    And I run the Machinability Advisor on the setup
    And I select the lower-power machine profile for the setup
    And I run the Machinability Advisor on the setup
    And I select the higher-power mill profile for the setup
    And I run the Machinability Advisor on the setup
    Then the Machinability Advisor flags a critical cutting hazard
    And the Machinability Advisor reports zero critical hazards
    And the lower-power machine flags a critical spindle-power stall
    And the higher-power mill reports no spindle-power stall

  Scenario: The Machinability Advisor flags inner-arc overload, full-depth finish, and chip-evacuation hazards on deep helical bores, and applying its recommended fixes clears all hazards
    Given a deep helical bore operation in aluminum without inner-arc feed compensation, with a full-depth finish pass, and without chip-clearing retracts
    When I run the Machinability Advisor on the setup
    And I apply the recommended Machinability Advisor fixes
    Then the Machinability Advisor flags a critical cutting hazard
    And the Machinability Advisor reports zero critical hazards
